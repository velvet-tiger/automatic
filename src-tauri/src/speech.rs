//! Dictation for the agent session message box.
//!
//! On macOS, speech from the microphone goes to `SFSpeechRecognizer`. The
//! words arrive as `speech-dictation` events while the user speaks. Other
//! platforms report dictation as unavailable, and the message box hides its
//! microphone button.
//!
//! Only one dictation runs at a time. Each runs on its own thread, which owns
//! every Objective-C object the dictation uses, because those objects cannot
//! move between threads. The thread waits for a stop signal, either from
//! [`stop`] or from the recognizer when it is done, then releases the
//! microphone and sends the `ended` event.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;

/// The event every dictation update arrives on.
pub const DICTATION_EVENT: &str = "speech-dictation";

/// One dictation update. `id` is the one the caller passed to [`start`], so a
/// listener can drop updates from a dictation it no longer shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DictationEvent {
    /// Everything heard so far. Each update replaces the one before it.
    Text {
        id: u64,
        text: String,
        /// The recognizer will not change this text again. The dictation ends next.
        #[serde(rename = "isFinal")]
        is_final: bool,
    },
    /// The dictation failed. `message` is plain words for the user. The
    /// dictation ends next.
    Error { id: u64, message: String },
    /// The microphone is off and no more updates follow.
    Ended { id: u64 },
}

/// Sends a dictation update to the app window.
pub type Emit = Arc<dyn Fn(DictationEvent) + Send + Sync>;

/// What macOS lets Automatic do with the microphone or speech recognition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// macOS has not asked the user yet.
    NotAsked,
    Allowed,
    /// The user said no.
    Denied,
    /// A device policy, such as parental controls or a profile, blocks it.
    Restricted,
}

/// Maps the raw `SFSpeechRecognizerAuthorizationStatus` value.
pub fn speech_access(raw: isize) -> Result<Access, String> {
    match raw {
        0 => Ok(Access::NotAsked),
        1 => Ok(Access::Denied),
        2 => Ok(Access::Restricted),
        3 => Ok(Access::Allowed),
        other => Err(format!(
            "macOS reported an unknown speech recognition permission ({})",
            other
        )),
    }
}

/// Maps the raw `AVAuthorizationStatus` value. Its order differs from the
/// speech one: 1 is restricted and 2 is denied.
pub fn microphone_access(raw: isize) -> Result<Access, String> {
    match raw {
        0 => Ok(Access::NotAsked),
        1 => Ok(Access::Restricted),
        2 => Ok(Access::Denied),
        3 => Ok(Access::Allowed),
        other => Err(format!(
            "macOS reported an unknown microphone permission ({})",
            other
        )),
    }
}

/// The two permissions dictation needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Microphone,
    SpeechRecognition,
}

/// Why dictation cannot start with this access, in words for the user.
/// `None` when access is allowed. A `NotAsked` answer means the prompt did
/// not resolve, which is also a refusal.
pub fn access_problem(permission: Permission, access: Access) -> Option<String> {
    let (what, pane) = match permission {
        Permission::Microphone => ("the microphone", "Microphone"),
        Permission::SpeechRecognition => ("speech recognition", "Speech Recognition"),
    };
    match access {
        Access::Allowed => None,
        Access::Denied | Access::NotAsked => Some(format!(
            "Automatic is not allowed to use {}. Turn it on in System Settings > Privacy & Security > {}.",
            what, pane
        )),
        Access::Restricted => Some(format!("This Mac does not allow apps to use {}.", what)),
    }
}

/// The error domain of the speech service on macOS 13 and earlier.
const ASSISTANT_ERROR_DOMAIN: &str = "kAFAssistantErrorDomain";
/// The service's "no speech detected" code.
const NO_SPEECH_CODE: isize = 1110;

/// Turns a recognizer error into a short message for the user.
pub fn recognition_error_message(domain: &str, code: isize, description: &str) -> String {
    if domain == ASSISTANT_ERROR_DOMAIN && code == NO_SPEECH_CODE {
        return "No speech was heard. Try again and speak after the microphone turns on.".into();
    }
    let description = description.trim();
    if description.is_empty() {
        format!(
            "Dictation stopped because of an error ({} {}).",
            domain, code
        )
    } else {
        format!("Dictation stopped: {}", description)
    }
}

/// A recognizer error, as plain values.
#[derive(Debug, Clone, Copy)]
pub struct RecognizerError<'a> {
    pub domain: &'a str,
    pub code: isize,
    pub description: &'a str,
}

/// Where a passage sits in the audio, in seconds from the start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub start: f64,
    pub duration: f64,
}

/// Everything heard in one dictation.
///
/// On-device recognition splits speech into passages at each pause. It
/// marks the last result of a passage with the passage's [`Span`], then
/// starts the next result from an empty text, all within one task. This
/// keeps the finished passages, so a pause does not lose them.
#[derive(Debug, Default)]
pub struct Transcript {
    finished: Vec<(Span, String)>,
}

impl Transcript {
    /// Takes the text of one result, and its span when it finishes a
    /// passage. Returns everything heard so far.
    pub fn hear(&mut self, text: &str, finished: Option<Span>) -> String {
        let text = text.trim();
        let mut unfinished = None;
        if !text.is_empty() {
            match finished {
                Some(span) => {
                    // The final result covers audio already heard: the last
                    // passage again, or all of it when a server recognizes it.
                    self.finished
                        .retain(|(earlier, _)| earlier.start + earlier.duration <= span.start);
                    self.finished.push((span, text.to_string()));
                }
                None => unfinished = Some(text),
            }
        }
        self.finished
            .iter()
            .map(|(_, passage)| passage.as_str())
            .chain(unfinished)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// What one recognizer callback means: the events to send, in order, and
/// whether the dictation ends. A final result or an error ends it.
pub fn callback_outcome(
    id: u64,
    heard: Option<(String, bool)>,
    error: Option<RecognizerError<'_>>,
) -> (Vec<DictationEvent>, bool) {
    let mut events = Vec::new();
    if let Some((text, is_final)) = heard {
        events.push(DictationEvent::Text { id, text, is_final });
        if is_final {
            return (events, true);
        }
    }
    let Some(error) = error else {
        return (events, false);
    };
    events.push(DictationEvent::Error {
        id,
        message: recognition_error_message(error.domain, error.code, error.description),
    });
    (events, true)
}

/// How a wait for a permission answer ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Wait<T> {
    Answered(T),
    /// A stop arrived first.
    Stopped,
    /// No answer came within the limit, or the answer can no longer come.
    TimedOut,
}

/// Whether a stop has been asked for. A closed stop channel also means stop.
pub fn stop_requested(stops: &mpsc::Receiver<()>) -> bool {
    !matches!(stops.try_recv(), Err(mpsc::TryRecvError::Empty))
}

/// Waits up to `limit` for an answer on `answers`, checking for a stop on
/// `stops` every `poll`, so a stop during a permission prompt is not held
/// up until the user answers.
pub fn wait_for_answer<T>(
    answers: &mpsc::Receiver<T>,
    stops: &mpsc::Receiver<()>,
    limit: Duration,
    poll: Duration,
) -> Wait<T> {
    let deadline = Instant::now() + limit;
    loop {
        if stop_requested(stops) {
            return Wait::Stopped;
        }
        let now = Instant::now();
        if now >= deadline {
            return Wait::TimedOut;
        }
        match answers.recv_timeout(poll.min(deadline - now)) {
            Ok(answer) => return Wait::Answered(answer),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Wait::TimedOut,
        }
    }
}

/// The dictation in progress.
struct Running {
    id: u64,
    /// Tells the dictation thread to stop.
    stop: mpsc::Sender<()>,
    worker: JoinHandle<()>,
}

impl Running {
    /// Stops the dictation and waits for its thread to release the microphone.
    fn halt(self) {
        // A send fails only when the thread has already stopped.
        let _ = self.stop.send(());
        if self.worker.join().is_err() {
            eprintln!("[automatic] the dictation thread for {} panicked", self.id);
        }
    }
}

/// A started dictation thread, and a receiver that answers once the thread
/// has started dictating or failed to.
type Spawned = Result<(JoinHandle<()>, mpsc::Receiver<Result<(), String>>), String>;

/// Holds the one dictation that may run.
struct Registry {
    current: Mutex<Option<Running>>,
    /// Held for the whole of a start, so two starts cannot both win.
    starting: Mutex<()>,
}

impl Registry {
    const fn new() -> Self {
        Self {
            current: Mutex::new(None),
            starting: Mutex::new(()),
        }
    }

    /// Removes the running dictation if `id` is `None` or matches it.
    fn take(&self, id: Option<u64>) -> Option<Running> {
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        match (&*current, id) {
            (Some(running), Some(id)) if running.id != id => None,
            _ => current.take(),
        }
    }

    /// Stops the dictation `id`, or any dictation when `id` is `None`. Does
    /// nothing when none matches, so it is safe to call twice.
    fn stop(&self, id: Option<u64>) {
        // Take it out first. Its thread locks `current` as it ends, so
        // joining it while holding the lock would deadlock.
        if let Some(running) = self.take(id) {
            running.halt();
        }
    }

    /// Stops any dictation, then runs `spawn` to start the next one.
    /// `spawn` gets the stop channel's two ends: a sender for the recognizer
    /// to signal the end with, and the receiver the thread waits on.
    fn start(
        &self,
        id: u64,
        spawn: impl FnOnce(mpsc::Sender<()>, mpsc::Receiver<()>) -> Spawned,
    ) -> Result<(), String> {
        let _starting = self.starting.lock().unwrap_or_else(|e| e.into_inner());
        self.stop(None);
        let ready = {
            // Spawn under the lock, so a thread that ends at once cannot
            // call `ended` before it is recorded.
            let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
            let (stop, stopped) = mpsc::channel();
            let (worker, ready) = spawn(stop.clone(), stopped)?;
            *current = Some(Running { id, stop, worker });
            ready
        };
        let outcome = ready
            .recv()
            .unwrap_or_else(|_| Err("Dictation stopped before it started.".into()));
        if outcome.is_err() {
            self.stop(Some(id));
        }
        outcome
    }

    /// Forgets the dictation `id` once its thread has stopped by itself.
    fn ended(&self, id: u64) {
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if current.as_ref().is_some_and(|r| r.id == id) {
            // Dropping the handle detaches the thread, which is this one.
            current.take();
        }
    }
}

static DICTATIONS: Registry = Registry::new();

/// Whether this build can dictate. On macOS it needs the microphone and
/// speech recognition usage descriptions in the app's Info.plist. Without
/// them, macOS ends the process when it asks for permission.
pub fn available() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::usage_descriptions_present()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Starts dictation `id`, stopping any dictation already running. Waits
/// while macOS asks the user for permission, so call it from a blocking
/// thread. Returns once the microphone is on. Updates follow as events
/// through `emit`.
pub fn start(id: u64, emit: Emit) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if !available() {
            return Err(UNAVAILABLE.into());
        }
        DICTATIONS.start(id, move |signal, signals| {
            let (answer, ready) = mpsc::sync_channel(1);
            let worker = std::thread::Builder::new()
                .name(format!("dictation-{}", id))
                .spawn(move || {
                    macos::run(id, &emit, signal, signals, answer);
                    DICTATIONS.ended(id);
                })
                .map_err(|e| {
                    eprintln!("[automatic] could not start the dictation thread: {}", e);
                    "Dictation could not start.".to_string()
                })?;
            Ok((worker, ready))
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (id, emit);
        Err(UNAVAILABLE.into())
    }
}

/// Stops dictation `id`, or any dictation when `id` is `None`. Safe to call
/// when nothing runs. Waits for the microphone to turn off, so call it from
/// a blocking thread.
pub fn stop(id: Option<u64>) {
    DICTATIONS.stop(id);
}

const UNAVAILABLE: &str = "Dictation is not available in this build of Automatic.";

/// What a start reports when a stop arrived before the microphone turned on.
/// The caller has already forgotten the dictation, so no one shows it.
const STOPPED_BEFORE_START: &str = "Dictation was stopped before it started.";

/// Longest one dictation runs. On-device recognition has no time limit of
/// its own, so this keeps a dictation nobody stops from recording forever.
const MAX_DICTATION: Duration = Duration::from_secs(5 * 60);

/// What the user sees when a dictation reaches [`MAX_DICTATION`].
const TIME_LIMIT_REACHED: &str =
    "Dictation stopped after 5 minutes. Click the microphone to keep going.";

#[cfg(target_os = "macos")]
mod macos {
    use std::panic::AssertUnwindSafe;
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::Bool;
    use objc2::AllocAnyThread;
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
    use objc2_avf_audio::{AVAudioEngine, AVAudioInputNode, AVAudioPCMBuffer, AVAudioTime};
    use objc2_foundation::{NSBundle, NSError, NSOperationQueue, NSString};
    use objc2_speech::{
        SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
        SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
    };

    use super::{
        access_problem, callback_outcome, microphone_access, speech_access, stop_requested,
        wait_for_answer, Access, DictationEvent, Emit, Permission, RecognizerError, Span,
        Transcript, Wait, MAX_DICTATION, STOPPED_BEFORE_START, TIME_LIMIT_REACHED,
    };

    /// Longest wait for the user to answer a permission prompt.
    const PROMPT_WAIT: Duration = Duration::from_secs(300);
    /// How often a permission wait checks for a stop.
    const STOP_POLL: Duration = Duration::from_millis(100);
    /// Audio frames per tap callback. About 20 ms at 48 kHz.
    const TAP_FRAMES: u32 = 1024;
    /// The input node's only bus.
    const INPUT_BUS: usize = 0;

    const MICROPHONE_USAGE: &str = "NSMicrophoneUsageDescription";
    const SPEECH_USAGE: &str = "NSSpeechRecognitionUsageDescription";

    pub fn usage_descriptions_present() -> bool {
        let bundle = NSBundle::mainBundle();
        [MICROPHONE_USAGE, SPEECH_USAGE].iter().all(|key| {
            bundle
                .objectForInfoDictionaryKey(&NSString::from_str(key))
                .is_some()
        })
    }

    /// Runs one dictation on the current thread. Answers on `ready` once the
    /// microphone is on or setup failed, then waits for a signal to stop.
    pub fn run(
        id: u64,
        emit: &Emit,
        signal: mpsc::Sender<()>,
        signals: mpsc::Receiver<()>,
        ready: mpsc::SyncSender<Result<(), String>>,
    ) {
        let closed = Arc::new(AtomicBool::new(false));
        let session = match Session::open(id, emit.clone(), signal, &signals, closed.clone()) {
            Ok(session) => session,
            Err(problem) => {
                let _ = ready.send(Err(problem));
                return;
            }
        };
        let _ = ready.send(Ok(()));
        // Either `stop` or the recognizer sends this. A closed channel also
        // means stop.
        let timed_out = matches!(
            signals.recv_timeout(MAX_DICTATION),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        session.close();
        if timed_out {
            emit(DictationEvent::Error {
                id,
                message: TIME_LIMIT_REACHED.into(),
            });
        }
        emit(DictationEvent::Ended { id });
    }

    /// The objects one dictation holds. They stay on the dictation thread.
    struct Session {
        engine: Retained<AVAudioEngine>,
        input: Retained<AVAudioInputNode>,
        request: Retained<SFSpeechAudioBufferRecognitionRequest>,
        task: Retained<SFSpeechRecognitionTask>,
        /// Kept so the recognizer outlives its task.
        _recognizer: Retained<SFSpeechRecognizer>,
        /// The queue the recognizer calls back on, kept off the main thread.
        _queue: Retained<NSOperationQueue>,
        /// Set before teardown, so the result handler stays quiet when the
        /// cancelled task reports its cancellation.
        closed: Arc<AtomicBool>,
    }

    impl Session {
        fn open(
            id: u64,
            emit: Emit,
            signal: mpsc::Sender<()>,
            signals: &mpsc::Receiver<()>,
            closed: Arc<AtomicBool>,
        ) -> Result<Self, String> {
            ensure_speech_access(signals)?;
            ensure_microphone_access(signals)?;

            let (recognizer, queue, request) = recognizer_and_request()?;
            let engine = unsafe { AVAudioEngine::new() };
            // SAFETY for every `guarded` call: AVAudioEngine reports some
            // failures, such as a missing input device, by raising an
            // Objective-C exception. `guarded` turns it into an error.
            let input = guarded("The microphone could not start", || unsafe {
                engine.inputNode()
            })?;

            let task = {
                let closed = closed.clone();
                let transcript = Mutex::new(Transcript::default());
                let handler = RcBlock::new(
                    move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                        if closed.load(Ordering::SeqCst) {
                            return;
                        }
                        // SAFETY: macOS passes each pointer either null or valid
                        // for the length of this call.
                        let (result, error) = unsafe { (result.as_ref(), error.as_ref()) };
                        on_result(id, &emit, &signal, &transcript, result, error);
                    },
                );
                // SAFETY: the request and handler are valid; the task retains both.
                unsafe { recognizer.recognitionTaskWithRequest_resultHandler(&request, &handler) }
            };

            let session = Self {
                engine,
                input,
                request,
                task,
                _recognizer: recognizer,
                _queue: queue,
                closed,
            };
            // A stop that arrived during setup wins before the microphone turns on.
            let started = if stop_requested(signals) {
                Err(STOPPED_BEFORE_START.to_string())
            } else {
                session.start_audio()
            };
            match started {
                Ok(()) => Ok(session),
                Err(problem) => {
                    session.close();
                    Err(problem)
                }
            }
        }

        /// Feeds the microphone into the request and turns it on.
        fn start_audio(&self) -> Result<(), String> {
            let format = guarded("The microphone could not start", || unsafe {
                self.input.outputFormatForBus(INPUT_BUS)
            })?;
            if unsafe { format.sampleRate() } <= 0.0 || unsafe { format.channelCount() } == 0 {
                return Err("No microphone was found. Connect one and try again.".into());
            }
            let tap_request = self.request.clone();
            let tap = RcBlock::new(
                move |buffer: NonNull<AVAudioPCMBuffer>, _when: NonNull<AVAudioTime>| {
                    // SAFETY: the buffer is valid for the length of this call.
                    // Appending from the audio thread is how Apple's own sample
                    // feeds the request.
                    unsafe { tap_request.appendAudioPCMBuffer(buffer.as_ref()) };
                },
            );
            // The node copies the block. No format means the node's own, so
            // a device change between the read above and this call cannot
            // cause a mismatch.
            guarded("The microphone could not start", || unsafe {
                self.input.installTapOnBus_bufferSize_format_block(
                    INPUT_BUS,
                    TAP_FRAMES,
                    None,
                    RcBlock::as_ptr(&tap),
                )
            })?;
            guarded("The microphone could not start", || unsafe {
                self.engine.prepare();
                self.engine.startAndReturnError()
            })?
            .map_err(|error| {
                format!(
                    "The microphone could not start: {}",
                    error.localizedDescription()
                )
            })
        }

        /// Turns the microphone off and cancels recognition. Text already
        /// sent stays in the message box.
        fn close(self) {
            self.closed.store(true, Ordering::SeqCst);
            // Apple's order: stop the audio, remove the tap, end the
            // request, end the task. Removing a tap that was never installed
            // does nothing.
            let closed = guarded("Dictation did not stop cleanly", || unsafe {
                self.engine.stop();
                self.input.removeTapOnBus(INPUT_BUS);
                self.request.endAudio();
                self.task.cancel();
            });
            if let Err(problem) = closed {
                eprintln!("[automatic] {}", problem);
            }
        }
    }

    /// A recognizer, the queue it calls back on, and its live audio request.
    type Recognition = (
        Retained<SFSpeechRecognizer>,
        Retained<NSOperationQueue>,
        Retained<SFSpeechAudioBufferRecognitionRequest>,
    );

    /// Creates the recognizer for the user's language, with its callbacks on
    /// a queue of its own, and a request for live audio.
    fn recognizer_and_request() -> Result<Recognition, String> {
        // SAFETY: plain allocation and init. Returns None when no language
        // the user has set is supported.
        let recognizer = unsafe { SFSpeechRecognizer::init(SFSpeechRecognizer::alloc()) }
            .ok_or("Dictation does not support the language this Mac is set to.")?;
        // SAFETY: property reads and writes on objects this thread owns.
        if !unsafe { recognizer.isAvailable() } {
            return Err("Speech recognition is not available right now. Check that Siri and Dictation are turned on, and that this Mac is online.".into());
        }
        // Without its own queue the recognizer calls back on the main thread.
        // One callback at a time, in order, so a late partial result cannot
        // land after the final one.
        let queue = NSOperationQueue::new();
        queue.setMaxConcurrentOperationCount(1);
        unsafe { recognizer.setQueue(&queue) };

        let request = unsafe { SFSpeechAudioBufferRecognitionRequest::new() };
        unsafe {
            request.setShouldReportPartialResults(true);
            // Keep speech on this Mac when it can be.
            if recognizer.supportsOnDeviceRecognition() {
                request.setRequiresOnDeviceRecognition(true);
            }
        }
        Ok((recognizer, queue, request))
    }

    /// Runs `call`, turning an Objective-C exception it raises into the
    /// plain error `what`. The exception's own text goes to the log, since
    /// it is written for developers. Without this, the exception would
    /// abort the app.
    fn guarded<R>(what: &str, call: impl FnOnce() -> R) -> Result<R, String> {
        objc2::exception::catch(AssertUnwindSafe(call)).map_err(|exception| {
            match exception {
                Some(exception) => eprintln!("[automatic] dictation: {}: {:?}", what, exception),
                None => eprintln!("[automatic] dictation: {}: an unknown exception", what),
            }
            format!("{}.", what)
        })
    }

    /// Reports one recognizer callback, and signals the end on a final
    /// result or an error. See [`callback_outcome`].
    fn on_result(
        id: u64,
        emit: &Emit,
        signal: &mpsc::Sender<()>,
        transcript: &Mutex<Transcript>,
        result: Option<&SFSpeechRecognitionResult>,
        error: Option<&NSError>,
    ) {
        // SAFETY: property reads on a result valid for this call.
        let heard = result.map(|result| unsafe {
            let text = result.bestTranscription().formattedString().to_string();
            // Only the last result of a passage has metadata.
            let finished = result.speechRecognitionMetadata().map(|metadata| Span {
                start: metadata.speechStartTimestamp(),
                duration: metadata.speechDuration(),
            });
            let mut transcript = transcript.lock().unwrap_or_else(|e| e.into_inner());
            (transcript.hear(&text, finished), result.isFinal())
        });
        let error = error.map(|error| {
            (
                error.domain().to_string(),
                error.code(),
                error.localizedDescription().to_string(),
            )
        });
        let (events, ends) = callback_outcome(
            id,
            heard,
            error
                .as_ref()
                .map(|(domain, code, description)| RecognizerError {
                    domain,
                    code: *code,
                    description,
                }),
        );
        for event in events {
            emit(event);
        }
        if ends {
            let _ = signal.send(());
        }
    }

    /// Asks for speech recognition permission if macOS has not asked yet.
    fn ensure_speech_access(signals: &mpsc::Receiver<()>) -> Result<(), String> {
        // SAFETY: a class method with no arguments.
        let mut access = speech_access(unsafe { SFSpeechRecognizer::authorizationStatus() }.0)?;
        if access == Access::NotAsked {
            let (answer, answered) = mpsc::channel();
            let handler = RcBlock::new(move |status: SFSpeechRecognizerAuthorizationStatus| {
                let _ = answer.send(status.0);
            });
            // SAFETY: the Info.plist has the usage description, which
            // `available` checked. macOS calls the handler on its own queue.
            unsafe { SFSpeechRecognizer::requestAuthorization(&handler) };
            access = match wait_for_answer(&answered, signals, PROMPT_WAIT, STOP_POLL) {
                Wait::Answered(raw) => speech_access(raw)?,
                Wait::Stopped => return Err(STOPPED_BEFORE_START.into()),
                Wait::TimedOut => {
                    return Err(
                        "macOS did not answer the speech recognition permission request.".into(),
                    )
                }
            };
        }
        access_problem(Permission::SpeechRecognition, access).map_or(Ok(()), Err)
    }

    /// Asks for microphone permission if macOS has not asked yet.
    fn ensure_microphone_access(signals: &mpsc::Receiver<()>) -> Result<(), String> {
        // SAFETY: a framework constant, set when AVFoundation loads.
        let audio =
            unsafe { AVMediaTypeAudio }.ok_or("macOS did not provide the audio media type.")?;
        let status: AVAuthorizationStatus =
            unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
        let mut access = microphone_access(status.0)?;
        if access == Access::NotAsked {
            let (answer, answered) = mpsc::channel();
            let handler = RcBlock::new(move |granted: Bool| {
                let _ = answer.send(granted.as_bool());
            });
            // SAFETY: the Info.plist has the usage description. macOS calls
            // the handler on its own queue.
            unsafe {
                AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler)
            };
            access = match wait_for_answer(&answered, signals, PROMPT_WAIT, STOP_POLL) {
                Wait::Answered(true) => Access::Allowed,
                Wait::Answered(false) => Access::Denied,
                Wait::Stopped => return Err(STOPPED_BEFORE_START.into()),
                Wait::TimedOut => {
                    return Err("macOS did not answer the microphone permission request.".into())
                }
            };
        }
        access_problem(Permission::Microphone, access).map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn events_serialise_with_a_kind_tag_and_camel_case_fields() {
        let text = DictationEvent::Text {
            id: 7,
            text: "hello there".into(),
            is_final: false,
        };
        assert_eq!(
            serde_json::to_value(&text).unwrap(),
            serde_json::json!({ "kind": "text", "id": 7, "text": "hello there", "isFinal": false })
        );
        assert_eq!(
            serde_json::to_value(DictationEvent::Error {
                id: 1,
                message: "no".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "error", "id": 1, "message": "no" })
        );
        assert_eq!(
            serde_json::to_value(DictationEvent::Ended { id: 2 }).unwrap(),
            serde_json::json!({ "kind": "ended", "id": 2 })
        );
    }

    fn error<'a>(domain: &'a str, code: isize, description: &'a str) -> RecognizerError<'a> {
        RecognizerError {
            domain,
            code,
            description,
        }
    }

    #[test]
    fn a_partial_result_reports_text_and_keeps_listening() {
        let (events, ends) = callback_outcome(4, Some(("hel".into(), false)), None);
        assert_eq!(
            events,
            vec![DictationEvent::Text {
                id: 4,
                text: "hel".into(),
                is_final: false
            }]
        );
        assert!(!ends);
    }

    #[test]
    fn a_final_result_ends_the_dictation() {
        let (events, ends) = callback_outcome(4, Some(("hello".into(), true)), None);
        assert_eq!(
            events,
            vec![DictationEvent::Text {
                id: 4,
                text: "hello".into(),
                is_final: true
            }]
        );
        assert!(ends);
    }

    #[test]
    fn an_error_ends_the_dictation_with_a_message() {
        let (events, ends) = callback_outcome(
            4,
            None,
            Some(error("kAFAssistantErrorDomain", 1110, "No speech detected")),
        );
        assert!(ends);
        assert!(matches!(
            &events[..],
            [DictationEvent::Error { id: 4, message }] if message.starts_with("No speech was heard")
        ));

        // A partial result that comes with an error reports both, then ends.
        let (events, ends) =
            callback_outcome(4, Some(("hel".into(), false)), Some(error("X", 1, "lost")));
        assert!(ends);
        assert_eq!(events.len(), 2);
    }

    fn span(start: f64, duration: f64) -> Option<Span> {
        Some(Span { start, duration })
    }

    /// The results macOS 27 sent for on-device speech with a pause in it.
    #[test]
    fn a_pause_keeps_the_words_before_it() {
        let mut transcript = Transcript::default();
        assert_eq!(transcript.hear("Fix the", None), "Fix the");
        assert_eq!(transcript.hear("Fix the bug", None), "Fix the bug");
        assert_eq!(
            transcript.hear("Fix the bug", span(0.0, 1.5)),
            "Fix the bug"
        );
        assert_eq!(transcript.hear("Then", None), "Fix the bug Then");
        assert_eq!(transcript.hear("Then add", None), "Fix the bug Then add");
        assert_eq!(
            transcript.hear("Then add a test", span(5.04, 1.05)),
            "Fix the bug Then add a test"
        );
        assert_eq!(
            transcript.hear("Thanks", None),
            "Fix the bug Then add a test Thanks"
        );
    }

    /// The final result repeats the last passage when nothing follows it.
    #[test]
    fn a_repeated_passage_is_not_added_twice() {
        let mut transcript = Transcript::default();
        transcript.hear("Fix the bug", span(0.0, 1.5));
        transcript.hear("Then add a test", span(5.04, 1.05));
        assert_eq!(
            transcript.hear("Then add a test.", span(5.04, 1.05)),
            "Fix the bug Then add a test."
        );
    }

    /// Server recognition sends one text for the whole dictation.
    #[test]
    fn a_result_for_the_whole_audio_replaces_its_passages() {
        let mut transcript = Transcript::default();
        transcript.hear("Fix the bug", span(0.0, 1.5));
        transcript.hear("Then add a test", span(5.04, 1.05));
        assert_eq!(
            transcript.hear("Fix the bug then add a test", span(0.0, 6.09)),
            "Fix the bug then add a test"
        );
    }

    #[test]
    fn an_empty_result_keeps_the_finished_passages() {
        let mut transcript = Transcript::default();
        assert_eq!(transcript.hear("", None), "");
        transcript.hear("Fix the bug", span(0.0, 1.5));
        assert_eq!(transcript.hear("", None), "Fix the bug");
        assert_eq!(transcript.hear(" ", span(0.0, 9.0)), "Fix the bug");
    }

    #[test]
    fn a_callback_with_nothing_changes_nothing() {
        assert_eq!(callback_outcome(4, None, None), (Vec::new(), false));
    }

    #[test]
    fn a_permission_wait_returns_the_answer() {
        let (answer, answers) = mpsc::channel();
        let (_stop, stops) = mpsc::channel::<()>();
        answer.send(3).unwrap();
        let waited = wait_for_answer(
            &answers,
            &stops,
            Duration::from_secs(5),
            Duration::from_millis(10),
        );
        assert_eq!(waited, Wait::Answered(3));
    }

    #[test]
    fn a_stop_ends_a_permission_wait_without_an_answer() {
        let (_answer, answers) = mpsc::channel::<i32>();
        let (stop, stops) = mpsc::channel();
        let started = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            let _ = stop.send(());
        });
        let waited = wait_for_answer(
            &answers,
            &stops,
            Duration::from_secs(30),
            Duration::from_millis(10),
        );
        assert_eq!(waited, Wait::Stopped);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_permission_wait_gives_up_at_its_limit() {
        let (_answer, answers) = mpsc::channel::<i32>();
        let (_stop, stops) = mpsc::channel::<()>();
        let waited = wait_for_answer(
            &answers,
            &stops,
            Duration::from_millis(30),
            Duration::from_millis(10),
        );
        assert_eq!(waited, Wait::TimedOut);
    }

    #[test]
    fn a_closed_stop_channel_counts_as_a_stop() {
        let (stop, stops) = mpsc::channel::<()>();
        assert!(!stop_requested(&stops));
        drop(stop);
        assert!(stop_requested(&stops));
    }

    #[test]
    fn maps_each_speech_status() {
        assert_eq!(speech_access(0), Ok(Access::NotAsked));
        assert_eq!(speech_access(1), Ok(Access::Denied));
        assert_eq!(speech_access(2), Ok(Access::Restricted));
        assert_eq!(speech_access(3), Ok(Access::Allowed));
        assert!(speech_access(4).is_err());
    }

    #[test]
    fn maps_each_microphone_status_in_its_own_order() {
        assert_eq!(microphone_access(0), Ok(Access::NotAsked));
        assert_eq!(microphone_access(1), Ok(Access::Restricted));
        assert_eq!(microphone_access(2), Ok(Access::Denied));
        assert_eq!(microphone_access(3), Ok(Access::Allowed));
        assert!(microphone_access(-1).is_err());
    }

    #[test]
    fn only_allowed_access_has_no_problem() {
        assert_eq!(
            access_problem(Permission::Microphone, Access::Allowed),
            None
        );
        let denied = access_problem(Permission::Microphone, Access::Denied).unwrap();
        assert!(
            denied.contains("Privacy & Security > Microphone"),
            "{denied}"
        );
        let unanswered = access_problem(Permission::SpeechRecognition, Access::NotAsked).unwrap();
        assert!(unanswered.contains("Speech Recognition"), "{unanswered}");
        let restricted = access_problem(Permission::SpeechRecognition, Access::Restricted).unwrap();
        assert!(restricted.contains("does not allow"), "{restricted}");
    }

    #[test]
    fn no_speech_gets_its_own_message() {
        let message =
            recognition_error_message("kAFAssistantErrorDomain", 1110, "No speech detected");
        assert!(message.starts_with("No speech was heard"), "{message}");
        assert_eq!(
            recognition_error_message("SFSpeechErrorDomain", 12, " Timed out "),
            "Dictation stopped: Timed out"
        );
        assert!(recognition_error_message("X", 3, "").contains("X 3"));
    }

    /// Spawns a fake dictation thread that runs until told to stop, and
    /// reports `outcome` as its setup result.
    fn fake_worker(
        outcome: Result<(), String>,
        stopped: Arc<Mutex<Vec<u64>>>,
        id: u64,
    ) -> impl FnOnce(mpsc::Sender<()>, mpsc::Receiver<()>) -> Spawned {
        move |_signal, signals| {
            let (answer, ready) = mpsc::sync_channel(1);
            let worker = std::thread::spawn(move || {
                let failed = outcome.is_err();
                let _ = answer.send(outcome);
                if !failed {
                    let _ = signals.recv();
                }
                stopped.lock().unwrap().push(id);
            });
            Ok((worker, ready))
        }
    }

    #[test]
    fn a_second_start_stops_the_first() {
        let registry = Registry::new();
        let stopped = Arc::new(Mutex::new(Vec::new()));
        registry
            .start(1, fake_worker(Ok(()), stopped.clone(), 1))
            .unwrap();
        registry
            .start(2, fake_worker(Ok(()), stopped.clone(), 2))
            .unwrap();
        assert_eq!(*stopped.lock().unwrap(), vec![1]);
        registry.stop(None);
        assert_eq!(*stopped.lock().unwrap(), vec![1, 2]);
    }

    #[test]
    fn stop_is_idempotent_and_ignores_other_ids() {
        let registry = Registry::new();
        let stopped = Arc::new(Mutex::new(Vec::new()));
        registry
            .start(5, fake_worker(Ok(()), stopped.clone(), 5))
            .unwrap();
        registry.stop(Some(4));
        assert!(stopped.lock().unwrap().is_empty());
        registry.stop(Some(5));
        registry.stop(Some(5));
        registry.stop(None);
        assert_eq!(*stopped.lock().unwrap(), vec![5]);
    }

    #[test]
    fn a_failed_start_reports_its_problem_and_leaves_nothing_running() {
        let registry = Registry::new();
        let stopped = Arc::new(Mutex::new(Vec::new()));
        let outcome = registry.start(3, fake_worker(Err("denied".into()), stopped.clone(), 3));
        assert_eq!(outcome, Err("denied".into()));
        assert!(registry.take(None).is_none());
    }

    #[test]
    fn a_dictation_that_ends_by_itself_is_forgotten() {
        let registry = Arc::new(Registry::new());
        let (done, finished) = mpsc::channel();
        let ending = registry.clone();
        registry
            .start(9, move |_signal, _signals| {
                let (answer, ready) = mpsc::sync_channel(1);
                let worker = std::thread::spawn(move || {
                    let _ = answer.send(Ok(()));
                    ending.ended(9);
                    let _ = done.send(());
                });
                Ok((worker, ready))
            })
            .unwrap();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(registry.take(None).is_none());
    }
}
