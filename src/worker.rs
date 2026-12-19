use std::sync::mpsc;
use std::thread::JoinHandle;

use futures::channel::mpsc::UnboundedSender;
use pyo3::prelude::*;

use crate::inputs::{InputSpec, InputValue};
use crate::outputs::format_traceback;
use crate::view_tree::{InputId, NodeId, SlotContent, SlotResult, parse_slot_content};

/// A UI input change, sent to the worker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputChange {
    pub input: InputId,
    pub value: InputValue,
}

/// What the UI sends to the worker, in the order the user did it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiEvent {
    Change(InputChange),
    /// A button click. With the button's `merge_clicks`, its clicks queued
    /// in one batch run the handler once. `seq` is the UI's sequence
    /// number of the click, echoed in `HandlerDone`.
    Click {
        button: InputId,
        merge_clicks: bool,
        seq: u64,
    },
}

/// What crosses from the worker to the UI: never carries a `Py` value.
#[derive(Debug)]
pub enum WorkerMessage {
    /// The visible slots that the following steps will update (the busy set).
    /// Sent before every step, and once more (usually empty) at the end of a
    /// round.
    Stale(Vec<NodeId>),
    Result(SlotResult),
    /// A button's handler starts running.
    HandlerRunning(InputId),
    /// A button's handler finished. `seq` is the click's (see
    /// `UiEvent::Click`), `error` its formatted exception; `written` are the
    /// values it wrote, for the UI's widgets.
    HandlerDone {
        button: InputId,
        seq: u64,
        error: Option<String>,
        written: Vec<(InputId, InputValue)>,
    },
    /// The engine itself raised: a picoapp bug, not an error of a user node.
    EngineError(String),
}

pub struct WorkerHandle {
    // `Option` so `Drop` can explicitly drop the sender (closing the
    // channel) *before* joining the thread, rather than relying on Rust's
    // automatic field drop order, which only runs after `Drop::drop`
    // returns — too late, since the join inside it would block forever
    // waiting for a channel that hasn't closed yet.
    sender: Option<mpsc::Sender<UiEvent>>,
    thread: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn send(&self, event: UiEvent) {
        // The receiving end only goes away when the worker thread itself
        // panicked; the event is then simply dropped.
        if let Some(sender) = &self.sender {
            let _ = sender.send(event);
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        // Drop the sender first so the worker loop's `recv()` returns Err
        // and the thread can exit; only then join it.
        self.sender.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Spawns the worker thread, which owns `engine` (a `picoapp._engine.Engine`)
/// and is the only thread that ever calls into Python. It starts the first
/// round right away, without waiting for a UI change, so the window can
/// appear before the first (possibly slow) evaluation finishes.
pub fn spawn(engine: Py<PyAny>, to_ui: UnboundedSender<WorkerMessage>) -> WorkerHandle {
    let (sender, receiver) = mpsc::channel::<UiEvent>();
    let thread = std::thread::Builder::new()
        .name("picoapp-worker".to_string())
        .spawn(move || worker_loop(engine, receiver, to_ui))
        .expect("failed to spawn picoapp-worker thread");

    WorkerHandle {
        sender: Some(sender),
        thread: Some(thread),
    }
}

fn worker_loop(
    engine: Py<PyAny>,
    receiver: mpsc::Receiver<UiEvent>,
    to_ui: UnboundedSender<WorkerMessage>,
) {
    // The first round starts without any event.
    let mut events = Vec::new();
    loop {
        run_round(&engine, &receiver, &to_ui, events);
        // Block until the next event. The channel closes when the UI drops
        // its `WorkerHandle`.
        let Ok(first) = receiver.recv() else {
            break;
        };
        let Some(pending) = drain_pending(&receiver, vec![first]) else {
            break;
        };
        events = pending;
    }
    // Channel closed: drop the engine while attached so every Py handle is
    // released correctly.
    Python::attach(|_py| drop(engine));
}

/// Applies `events` in order (value changes, and clicks running their
/// handlers), then steps until no visible slot is stale. Events that arrive in
/// between are applied before the next step, which then picks the
/// highest-priority stale slot of the new state (re-plan instead of finishing
/// a stale plan).
fn run_round(
    engine: &Py<PyAny>,
    receiver: &mpsc::Receiver<UiEvent>,
    to_ui: &UnboundedSender<WorkerMessage>,
    mut events: Vec<UiEvent>,
) {
    loop {
        for segment in segments(events) {
            let message = match segment {
                Segment::Changes(changes) => {
                    match Python::attach(|py| set_values(engine.bind(py), &changes)) {
                        Ok(()) => continue,
                        Err(message) => WorkerMessage::EngineError(message),
                    }
                }
                Segment::Click { button, seq } => {
                    if to_ui
                        .unbounded_send(WorkerMessage::HandlerRunning(button))
                        .is_err()
                    {
                        return;
                    }
                    match Python::attach(|py| click(engine.bind(py), button)) {
                        Ok((error, written)) => WorkerMessage::HandlerDone {
                            button,
                            seq,
                            error,
                            written,
                        },
                        Err(message) => WorkerMessage::EngineError(message),
                    }
                }
            };
            let failed = matches!(message, WorkerMessage::EngineError(_));
            if to_ui.unbounded_send(message).is_err() || failed {
                return;
            }
        }

        let stale = Python::attach(|py| stale_visible_slots(engine.bind(py)));
        let stale = match stale {
            Ok(stale) => stale,
            Err(message) => {
                let _ = to_ui.unbounded_send(WorkerMessage::EngineError(message));
                return;
            }
        };
        let idle = stale.is_empty();
        if to_ui.unbounded_send(WorkerMessage::Stale(stale)).is_err() || idle {
            // Done, or the UI is gone.
            return;
        }

        let result = Python::attach(|py| step(engine.bind(py)));
        let message = match result {
            Ok(Some(result)) => WorkerMessage::Result(result),
            // Can't happen after a non-empty stale set; end the round rather
            // than loop.
            Ok(None) => return,
            Err(message) => WorkerMessage::EngineError(message),
        };
        let failed = matches!(message, WorkerMessage::EngineError(_));
        if to_ui.unbounded_send(message).is_err() || failed {
            return;
        }

        // The UI dropped its handle (window closed): stop instead of
        // evaluating the rest of the round for nobody.
        let Some(pending) = drain_pending(receiver, Vec::new()) else {
            return;
        };
        events = pending;
    }
}

/// Writes `changes` into the inputs.
fn set_values(engine: &Bound<'_, PyAny>, changes: &[InputChange]) -> Result<(), String> {
    let pairs: Vec<(u64, InputValue)> = changes
        .iter()
        .map(|change| (change.input.0, change.value))
        .collect();
    engine
        .call_method1("set_values", (pairs,))
        .map(|_| ())
        .map_err(|err| format_traceback(engine.py(), &err))
}

/// The visible slots the next steps will update.
fn stale_visible_slots(engine: &Bound<'_, PyAny>) -> Result<Vec<NodeId>, String> {
    let call = || -> PyResult<Vec<NodeId>> {
        let stale: Vec<u64> = engine.call_method0("stale_visible_slots")?.extract()?;
        Ok(stale.into_iter().map(NodeId).collect())
    };
    call().map_err(|err| format_traceback(engine.py(), &err))
}

/// The handler error and the written values of an `Engine.click`.
type ClickResult = (Option<String>, Vec<(InputId, InputValue)>);

/// Runs a button's handler (`Engine.click`). `Err` only if the engine itself
/// raised; the handler's own exception is part of the result.
fn click(engine: &Bound<'_, PyAny>, button: InputId) -> Result<ClickResult, String> {
    let call = || -> PyResult<ClickResult> {
        let (error, written): (Option<String>, Vec<(u64, InputSpec)>) =
            engine.call_method1("click", (button.0,))?.extract()?;
        let written = written
            .into_iter()
            .filter_map(|(id, spec)| spec.value().map(|value| (InputId(id), value)))
            .collect();
        Ok((error, written))
    };
    call().map_err(|err| format_traceback(engine.py(), &err))
}

/// Runs one `Engine.step` and parses its result.
fn step(engine: &Bound<'_, PyAny>) -> Result<Option<SlotResult>, String> {
    let call = || -> PyResult<Option<SlotResult>> {
        let result = engine.call_method0("step")?;
        if result.is_none() {
            return Ok(None);
        }
        let (node, _version, content): (u64, u64, Bound<'_, PyAny>) = result.extract()?;
        let content = match parse_slot_content(&content) {
            Ok(content) => content,
            Err(err) => {
                // The UI keeps showing the slot's previous content, so the
                // engine must treat that one as shown, too.
                engine.call_method1("reject", (node,))?;
                SlotContent::Error(format_traceback(engine.py(), &err))
            }
        };
        Ok(Some(SlotResult {
            node: NodeId(node),
            content,
        }))
    };
    call().map_err(|err| format_traceback(engine.py(), &err))
}

/// Collects all events already queued behind `events`, without blocking.
/// Returns `None` once the UI has dropped its `WorkerHandle`.
fn drain_pending(
    receiver: &mpsc::Receiver<UiEvent>,
    mut events: Vec<UiEvent>,
) -> Option<Vec<UiEvent>> {
    loop {
        match receiver.try_recv() {
            Ok(event) => events.push(event),
            Err(mpsc::TryRecvError::Empty) => return Some(events),
            Err(mpsc::TryRecvError::Disconnected) => return None,
        }
    }
}

/// A run of value changes (applied together), or one click.
#[derive(Debug, Clone, PartialEq)]
enum Segment {
    Changes(Vec<InputChange>),
    Click { button: InputId, seq: u64 },
}

/// Splits a batch of events into segments, keeping their order, so a handler
/// sees every change the user made before clicking. Changes between two
/// clicks are coalesced. Of a merging button's clicks, only the last one in
/// the batch is kept, so its (idempotent) handler sees the newest values.
fn segments(events: Vec<UiEvent>) -> Vec<Segment> {
    let superseded = |index: usize, button: InputId| {
        events[index + 1..]
            .iter()
            .any(|later| matches!(later, UiEvent::Click { button: b, .. } if *b == button))
    };
    let kept: Vec<UiEvent> = events
        .iter()
        .enumerate()
        .filter(|(index, event)| match event {
            UiEvent::Click {
                button,
                merge_clicks: true,
                ..
            } => !superseded(*index, *button),
            _ => true,
        })
        .map(|(_, event)| *event)
        .collect();

    let mut segments = Vec::new();
    let mut changes = Vec::new();
    for event in kept {
        match event {
            UiEvent::Change(change) => changes.push(change),
            UiEvent::Click { button, seq, .. } => {
                if !changes.is_empty() {
                    segments.push(Segment::Changes(coalesce(std::mem::take(&mut changes))));
                }
                segments.push(Segment::Click { button, seq });
            }
        }
    }
    if !changes.is_empty() {
        segments.push(Segment::Changes(coalesce(changes)));
    }
    segments
}

/// Keeps the latest value per input (latest value wins, no queue), in the
/// order in which the inputs first changed.
fn coalesce(changes: Vec<InputChange>) -> Vec<InputChange> {
    let mut coalesced: Vec<InputChange> = Vec::new();
    for change in changes {
        match coalesced.iter_mut().find(|c| c.input == change.input) {
            Some(existing) => existing.value = change.value,
            None => coalesced.push(change),
        }
    }
    coalesced
}

#[cfg(test)]
mod tests {
    use futures::channel::mpsc::unbounded;
    use pyo3::types::PyDict;

    use super::*;

    fn change(input: u64, value: f64) -> InputChange {
        InputChange {
            input: InputId(input),
            value: InputValue::F64(value),
        }
    }

    fn ev_change(input: u64, value: f64) -> UiEvent {
        UiEvent::Change(change(input, value))
    }

    fn ev_click(button: u64, merge_clicks: bool, seq: u64) -> UiEvent {
        UiEvent::Click {
            button: InputId(button),
            merge_clicks,
            seq,
        }
    }

    fn seg_click(button: u64, seq: u64) -> Segment {
        Segment::Click {
            button: InputId(button),
            seq,
        }
    }

    /// Collects `count` messages from the worker (or fails after 5 s).
    fn receive(
        from_worker: &mut futures::channel::mpsc::UnboundedReceiver<WorkerMessage>,
        count: usize,
    ) -> Vec<String> {
        let mut messages = Vec::new();
        let start = std::time::Instant::now();
        while messages.len() < count && start.elapsed() < std::time::Duration::from_secs(5) {
            match from_worker.try_recv() {
                Ok(message) => messages.push(format!("{message:?}")),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
        messages
    }

    /// Builds an engine stand-in from Python source defining `engine`.
    fn python_engine(code: &std::ffi::CStr) -> Py<PyAny> {
        Python::initialize();
        Python::attach(|py| {
            let locals = PyDict::new(py);
            py.run(code, None, Some(&locals)).unwrap();
            locals.get_item("engine").unwrap().unwrap().unbind()
        })
    }

    #[test]
    fn coalesce_keeps_the_latest_value_per_input() {
        let changes = vec![
            change(1, 1.0),
            change(2, 5.0),
            change(1, 2.0),
            change(1, 3.0),
        ];
        assert_eq!(coalesce(changes), vec![change(1, 3.0), change(2, 5.0)]);
    }

    #[test]
    fn coalesce_keeps_distinct_inputs_in_first_change_order() {
        let changes = vec![change(2, 1.0), change(1, 1.0)];
        assert_eq!(coalesce(changes), vec![change(2, 1.0), change(1, 1.0)]);
    }

    #[test]
    fn segments_keep_changes_before_a_click() {
        let events = vec![ev_change(1, 1.0), ev_click(9, false, 1), ev_change(1, 2.0)];
        assert_eq!(
            segments(events),
            vec![
                Segment::Changes(vec![change(1, 1.0)]),
                seg_click(9, 1),
                Segment::Changes(vec![change(1, 2.0)]),
            ]
        );
    }

    #[test]
    fn segments_coalesce_changes_between_clicks() {
        let events = vec![ev_change(1, 1.0), ev_change(2, 5.0), ev_change(1, 3.0)];
        assert_eq!(
            segments(events),
            vec![Segment::Changes(vec![change(1, 3.0), change(2, 5.0)])]
        );
    }

    #[test]
    fn segments_keep_every_click_of_a_non_merging_button() {
        let events = vec![
            ev_click(9, false, 1),
            ev_click(9, false, 2),
            ev_click(9, false, 3),
        ];
        assert_eq!(
            segments(events),
            vec![seg_click(9, 1), seg_click(9, 2), seg_click(9, 3)]
        );
    }

    #[test]
    fn segments_keep_only_the_last_click_of_a_merging_button() {
        let events = vec![
            ev_click(9, true, 1),
            ev_change(1, 1.0),
            ev_click(8, true, 2),
            ev_click(9, true, 3),
        ];
        assert_eq!(
            segments(events),
            vec![
                Segment::Changes(vec![change(1, 1.0)]),
                seg_click(8, 2),
                seg_click(9, 3),
            ]
        );
    }

    #[test]
    fn click_sends_handler_running_and_done_with_written_values() {
        let engine = python_engine(
            c"
class Engine:
    def __init__(self):
        self.clicked = []
    def stale_visible_slots(self):
        return []
    def click(self, button_id):
        # Rust dispatches on the class name; defined here since `py.run`'s
        # locals are not the methods' globals.
        class Slider:
            _name = 'offset'
            _min = -50.0
            _value = -5.0
            _max = 50.0
            _decimal_places = None
        self.clicked.append(button_id)
        return ('boom' if len(self.clicked) > 1 else None, [(5, Slider())])
engine = Engine()
",
        );
        let (to_ui, mut from_worker) = unbounded();
        let worker = spawn(engine, to_ui);
        assert_eq!(receive(&mut from_worker, 1), vec!["Stale([])"]);

        worker.send(ev_click(9, false, 1));
        worker.send(ev_click(9, false, 2));
        // Both clicks run, whether they arrive in one batch or two; each
        // round ends with its (empty) stale set.
        let mut messages = Vec::new();
        while messages.len() < 4 {
            let [message] = <[String; 1]>::try_from(receive(&mut from_worker, 1))
                .expect("worker sent no message within 5s");
            if message != "Stale([])" {
                messages.push(message);
            }
        }
        drop(worker);
        assert_eq!(
            messages,
            vec![
                "HandlerRunning(InputId(9))",
                "HandlerDone { button: InputId(9), seq: 1, error: None, written: [(InputId(5), F64(-5.0))] }",
                "HandlerRunning(InputId(9))",
                "HandlerDone { button: InputId(9), seq: 2, error: Some(\"boom\"), written: [(InputId(5), F64(-5.0))] }",
            ]
        );
    }

    #[test]
    fn click_exception_becomes_an_engine_error() {
        let engine = python_engine(
            c"
class Engine:
    def stale_visible_slots(self):
        return []
    def click(self, button_id):
        raise RuntimeError('engine bug')
engine = Engine()
",
        );
        let (to_ui, mut from_worker) = unbounded();
        let worker = spawn(engine, to_ui);
        assert_eq!(receive(&mut from_worker, 1), vec!["Stale([])"]);

        worker.send(ev_click(9, false, 1));
        let messages = receive(&mut from_worker, 2);
        drop(worker);
        assert_eq!(messages[0], "HandlerRunning(InputId(9))");
        assert!(messages[1].contains("engine bug"), "{messages:?}");
    }

    #[test]
    fn first_round_sends_stale_set_result_and_final_stale_set() {
        let engine = python_engine(
            c"
class Engine:
    def __init__(self):
        self.pending = True
    def set_values(self, changes):
        raise AssertionError('the first round has no changes')
    def stale_visible_slots(self):
        return [7] if self.pending else []
    def step(self):
        self.pending = False
        return (7, 1, 'boom')
engine = Engine()
",
        );
        let (to_ui, mut from_worker) = unbounded();
        let worker = spawn(engine, to_ui);

        // Keep the handle alive (a dropped handle ends the round early) until
        // the round's three messages arrived.
        let mut messages = Vec::new();
        let start = std::time::Instant::now();
        while messages.len() < 3 && start.elapsed() < std::time::Duration::from_secs(5) {
            match from_worker.try_recv() {
                Ok(message) => messages.push(format!("{message:?}")),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
        drop(worker);
        assert_eq!(
            messages,
            vec![
                "Stale([NodeId(7)])".to_string(),
                "Result(SlotResult { node: NodeId(7), content: Error(\"boom\") })".to_string(),
                "Stale([])".to_string(),
            ]
        );
    }

    #[test]
    fn engine_exception_becomes_an_engine_error() {
        let engine = python_engine(
            c"
class Engine:
    def stale_visible_slots(self):
        raise RuntimeError('engine bug')
engine = Engine()
",
        );
        let (to_ui, mut from_worker) = unbounded();
        drop(spawn(engine, to_ui));

        let message = from_worker.try_recv().unwrap();
        assert!(
            matches!(&message, WorkerMessage::EngineError(m) if m.contains("engine bug")),
            "{message:?}"
        );
    }

    #[test]
    fn unparsable_content_is_rejected_and_sent_as_an_error() {
        let engine = python_engine(
            c"
class Engine:
    def __init__(self):
        self.pending = True
        self.rejected = []
    def stale_visible_slots(self):
        return [3] if self.pending else []
    def step(self):
        self.pending = False
        return (3, 1, object())
    def reject(self, node_id):
        self.rejected.append(node_id)
engine = Engine()
",
        );
        let engine_for_check = Python::attach(|py| engine.clone_ref(py));
        let (to_ui, mut from_worker) = unbounded();
        drop(spawn(engine, to_ui));

        let messages: Vec<WorkerMessage> =
            std::iter::from_fn(|| from_worker.try_recv().ok()).collect();
        assert!(
            matches!(
                &messages[1],
                WorkerMessage::Result(SlotResult { node: NodeId(3), content: SlotContent::Error(m) })
                    if m.contains("Invalid output type")
            ),
            "{messages:?}"
        );
        let rejected: Vec<u64> = Python::attach(|py| {
            engine_for_check
                .getattr(py, "rejected")
                .unwrap()
                .extract(py)
                .unwrap()
        });
        assert_eq!(rejected, vec![3]);
    }

    #[test]
    fn round_stops_when_the_ui_drops_its_handle() {
        let engine = python_engine(
            c"
class Engine:
    def __init__(self):
        self.steps = 0
    def stale_visible_slots(self):
        return [1] if self.steps < 50 else []
    def step(self):
        self.steps += 1
        __import__('time').sleep(0.01)
        return (1, self.steps, 'slow')
engine = Engine()
",
        );
        let engine_for_check = Python::attach(|py| engine.clone_ref(py));
        // The UI's message receiver stays alive (as a gpui task's would), only
        // the handle is dropped.
        let (to_ui, _from_worker) = unbounded();
        drop(spawn(engine, to_ui));

        let steps: u64 = Python::attach(|py| {
            engine_for_check
                .getattr(py, "steps")
                .unwrap()
                .extract(py)
                .unwrap()
        });
        assert!(
            steps < 50,
            "the round ran all {steps} steps after the handle was dropped"
        );
    }

    /// Regression test for a deadlock: `WorkerHandle::drop` used to call
    /// `thread.join()` while `self.sender` was still alive (a struct's
    /// fields are only dropped *after* its custom `Drop::drop` body
    /// returns), so the worker's `recv()` never saw a closed channel and
    /// the join blocked forever. Runs the drop on a background thread and
    /// polls a flag with a bounded timeout instead of joining directly, so
    /// a regression here fails this test instead of hanging the suite.
    #[test]
    fn dropping_the_last_worker_handle_does_not_hang() {
        let engine = python_engine(
            c"
class Engine:
    def stale_visible_slots(self):
        return []
engine = Engine()
",
        );
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done_writer = done.clone();
        std::thread::spawn(move || {
            let (to_ui, _from_worker) = unbounded();
            let worker = spawn(engine, to_ui);
            drop(worker);
            done_writer.store(true, std::sync::atomic::Ordering::SeqCst);
        });

        let start = std::time::Instant::now();
        while !done.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "dropping WorkerHandle did not complete within 5s (deadlock regression)"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
