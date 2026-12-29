//! The Mac's own speech recognition, on this Mac: nothing that is said goes to Apple.
//!
//! Like on Windows it listens twice. First for ordinary language. When that isn't a name in the playlist, it gets the same sound
//! again, now with the names that look like it as a hint.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use block2::RcBlock;
use objc2::{
    AllocAnyThread,
    rc::{Retained, autoreleasepool},
    runtime::Bool,
};
use objc2_avf_audio::{AVAudioApplication, AVAudioEngine, AVAudioFile, AVAudioPCMBuffer, AVAudioTime};
use objc2_foundation::{NSArray, NSCopying, NSError, NSLocale, NSOperationQueue, NSString, NSURL};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask, SFSpeechRecognitionTaskHint,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};

use super::{
    Heard, News,
    names::{Names, is_as_long, is_breath},
};
use crate::log::log;

/// How long it waits for somebody to begin.
const PATIENCE: Duration = Duration::from_secs(8);
/// Nobody searches for this long. Music or a TV in the room would otherwise keep it going.
const LONGEST: Duration = Duration::from_secs(15);
/// No new words for this long ends a search. The words come a little later than the voice.
const PAUSE: Duration = Duration::from_millis(1400);
/// For its last thoughts.
const FINISH: Duration = Duration::from_secs(3);
/// The Mac asks the user twice, the first time.
const ANSWER: Duration = Duration::from_secs(120);
const TICK: Duration = Duration::from_millis(50);
const PIECE: u32 = 2048;
/// Apple's own limit.
const MAX_HINTS: usize = 100;
/// In a quiet room, and somebody close to the microphone, in decibels.
const QUIET: f32 = -50.0;
const LOUD: f32 = -14.0;

pub enum Input {
    Microphone,
    /// For tests.
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    File(PathBuf),
}

impl Input {
    /// Development builds can listen to a recording, so that a test doesn't need somebody to speak.
    pub fn get() -> Self {
        #[cfg(debug_assertions)]
        if let Some(file) = std::env::var_os("MANGOIPTV_VOICE").map(PathBuf::from).filter(|x| x.exists()) {
            return Self::File(file);
        }
        Self::Microphone
    }
}

/// A piece of sound.
struct Piece(Retained<AVAudioPCMBuffer>);
// SAFETY: nobody changes it once it's in here.
unsafe impl Send for Piece {}

type Sound = Arc<Mutex<Vec<Piece>>>;

/// What it made of the sound so far, the best first.
struct Guess {
    texts: Vec<String>,
    last: bool,
}

pub fn listen(input: &Input, names: JoinHandle<Names>, stopped: impl Fn() -> bool, tell: impl Fn(News)) -> Result<Heard> {
    autoreleasepool(|_| listen_in_pool(input, names, stopped, tell))
}

fn listen_in_pool(input: &Input, names: JoinHandle<Names>, stopped: impl Fn() -> bool, tell: impl Fn(News)) -> Result<Heard> {
    if !may_understand(&stopped) || (matches!(input, Input::Microphone) && !may_listen(&stopped)) {
        return Ok(if stopped() { Heard::Nothing } else { Heard::NoMicrophone });
    }
    let Some(recognizer) = find_recognizer() else {
        return Ok(Heard::NotInstalled);
    };
    let sound = Sound::default();
    let ear = Ear::new(&recognizer, &[]);
    let (level_to, levels) = channel();
    let microphone = match input {
        Input::Microphone => match Microphone::open(&ear, &sound, level_to) {
            Ok(x) => Some(x),
            Err(e) => {
                log(format!("The microphone can't be opened: {e:#}"));
                return Ok(Heard::NoMicrophone);
            }
        },
        Input::File(file) => {
            for piece in read(file)? {
                ear.hear(&piece);
                lock(&sound).push(piece);
            }
            ear.end();
            None
        }
    };
    tell(News::Listening);

    let started = Instant::now();
    let mut texts: Vec<String> = Vec::new();
    let mut changed = started;
    let mut problem = None;
    let mut done = false;
    while !stopped() && started.elapsed() < LONGEST {
        let speaking = texts.first().is_some_and(|x| !is_breath(x));
        if (speaking && changed.elapsed() > PAUSE) || (!speaking && started.elapsed() > PATIENCE) {
            break;
        }
        match ear.wait(TICK) {
            Some(Ok(guess)) => {
                done = guess.last;
                if take(&mut texts, guess) {
                    changed = Instant::now();
                    if !is_breath(&texts[0]) {
                        tell(News::Words { text: texts[0].clone() });
                    }
                }
            }
            Some(Err(e)) => {
                problem = Some(e);
                done = true;
            }
            None => {}
        }
        if let Some(level) = levels.try_iter().last() {
            tell(News::Level { level });
        }
        if done {
            break;
        }
    }
    // Turns the microphone off, before anything else.
    drop(microphone);
    if !done {
        ear.end();
        ear.finish(&mut texts);
    }
    if texts.first().is_none_or(|x| is_breath(x)) {
        return match problem {
            // Speech recognition is off as a whole.
            Some(e) if e.domain().to_string() == "kLSRErrorDomain" => {
                log(format!("Speech recognition doesn't work: {}", e.localizedDescription()));
                Ok(Heard::NotInstalled)
            }
            _ => Ok(Heard::Nothing),
        };
    }
    let names = names.join().unwrap_or_else(|_| Names::new([]));
    Ok(Heard::Search { text: choose(&recognizer, &texts, &lock(&sound), &names) })
}

/// Prefers names that are in the playlist, but never at any price: people also search for actors and other words.
fn choose(recognizer: &SFSpeechRecognizer, texts: &[String], sound: &[Piece], names: &Names) -> String {
    if let Some(name) = names.find(&texts[0]) {
        return name;
    }
    let hints: Vec<String> = names.find_alike(texts).into_iter().map(|x| x.shown).take(MAX_HINTS).collect();
    let mut again = Vec::new();
    if !hints.is_empty() {
        let ear = Ear::new(recognizer, &hints);
        sound.iter().for_each(|x| ear.hear(x));
        ear.end();
        ear.finish(&mut again);
    }
    let better = again.iter().find_map(|x| names.find(x)).filter(|x| is_as_long(x, &texts[0]));
    better.or_else(|| texts.iter().skip(1).find_map(|x| names.find(x))).unwrap_or_else(|| texts[0].clone())
}

/// Whether the best one is new. The last word on it is sometimes empty, and then what it had is still better.
fn take(texts: &mut Vec<String>, guess: Guess) -> bool {
    if guess.texts.first().is_none_or(|x| x.is_empty()) {
        return false;
    }
    let new = texts.first() != guess.texts.first();
    *texts = guess.texts;
    new
}

/// Everything needed to listen once.
struct Ear {
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    news: Receiver<Result<Guess, Retained<NSError>>>,
}

impl Ear {
    fn new(recognizer: &SFSpeechRecognizer, hints: &[String]) -> Self {
        let (to, news) = channel();
        let handler = RcBlock::new(move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
            // SAFETY: the Mac gives one of the two, and nothing otherwise.
            let guess = unsafe { result.as_ref() }.map(|result| unsafe {
                let mut texts = vec![result.bestTranscription().formattedString().to_string()];
                for other in result.transcriptions() {
                    let text = other.formattedString().to_string();
                    if !texts.contains(&text) {
                        texts.push(text);
                    }
                }
                Ok(Guess { texts, last: result.isFinal() })
            });
            let error = unsafe { Retained::retain(error) }.map(Err);
            if let Some(news) = guess.or(error) {
                _ = to.send(news);
            }
        });
        // SAFETY: plain calls on new objects.
        unsafe {
            let request = SFSpeechAudioBufferRecognitionRequest::new();
            request.setRequiresOnDeviceRecognition(true);
            request.setShouldReportPartialResults(true);
            request.setAddsPunctuation(false);
            request.setTaskHint(SFSpeechRecognitionTaskHint::Search);
            let hints: Vec<_> = hints.iter().map(|x| NSString::from_str(x)).collect();
            request.setContextualStrings(&NSArray::from_retained_slice(&hints));
            let task = recognizer.recognitionTaskWithRequest_resultHandler(&request, &handler);
            Self { request, task, news }
        }
    }

    fn hear(&self, sound: &Piece) {
        // SAFETY: a plain call.
        unsafe { self.request.appendAudioPCMBuffer(&sound.0) };
    }

    fn end(&self) {
        // SAFETY: as above.
        unsafe { self.request.endAudio() };
    }

    fn wait(&self, time: Duration) -> Option<Result<Guess, Retained<NSError>>> {
        match self.news.recv_timeout(time) {
            Ok(x) => Some(x),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(time);
                None
            }
        }
    }

    /// Waits for what it finally makes of everything.
    fn finish(&self, texts: &mut Vec<String>) {
        let started = Instant::now();
        while let Some(left) = FINISH.checked_sub(started.elapsed()) {
            let Some(Ok(guess)) = self.wait(left) else { return };
            let last = guess.last;
            take(texts, guess);
            if last {
                return;
            }
        }
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        // SAFETY: also fine when it was over already.
        unsafe { self.task.cancel() };
    }
}

/// On as long as this exists.
struct Microphone(Retained<AVAudioEngine>);

impl Microphone {
    fn open(ear: &Ear, sound: &Sound, level: std::sync::mpsc::Sender<u32>) -> Result<Self> {
        let (request, sound) = (ear.request.clone(), sound.clone());
        // SAFETY: the format is the microphone's own. The Mac lends the buffer, so a copy is kept.
        unsafe {
            let engine = AVAudioEngine::new();
            let input = engine.inputNode();
            let format = input.outputFormatForBus(0);
            // The Mac closes the whole app when asked to listen without a microphone.
            if format.sampleRate() <= 0.0 || format.channelCount() == 0 {
                return Err(anyhow!("there is none"));
            }
            let block = RcBlock::new(move |buffer: std::ptr::NonNull<AVAudioPCMBuffer>, _: std::ptr::NonNull<AVAudioTime>| {
                let buffer = buffer.as_ref();
                request.appendAudioPCMBuffer(buffer);
                _ = level.send(get_level(buffer));
                lock(&sound).push(Piece(buffer.copy()));
            });
            // Without a format it's always the microphone's own. The Mac closes the app over one that just changed.
            input.installTapOnBus_bufferSize_format_block(0, PIECE, None, RcBlock::as_ptr(&block));
            engine.prepare();
            let opened = Self(engine);
            opened.0.startAndReturnError().map_err(|e| anyhow!("{}", e.localizedDescription()))?;
            Ok(opened)
        }
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        // SAFETY: plain calls.
        unsafe {
            self.0.stop();
            self.0.inputNode().removeTapOnBus(0);
        }
    }
}

/// How loud it is, up to 100.
fn get_level(sound: &AVAudioPCMBuffer) -> u32 {
    // SAFETY: the first channel has as many numbers as it says.
    let numbers = unsafe {
        let channels = sound.floatChannelData();
        if channels.is_null() {
            return 0;
        }
        std::slice::from_raw_parts((*channels).as_ptr(), sound.frameLength() as usize)
    };
    let power = numbers.iter().map(|x| x * x).sum::<f32>() / numbers.len().max(1) as f32;
    let decibels = 10.0 * power.max(1e-10).log10();
    (((decibels - QUIET) / (LOUD - QUIET)).clamp(0.0, 1.0) * 100.0) as u32
}

fn read(file: &std::path::Path) -> Result<Vec<Piece>> {
    let problem = |e: Retained<NSError>| anyhow!("{}", e.localizedDescription());
    // SAFETY: plain calls, with a buffer that is made for the file.
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
        let file = AVAudioFile::initForReading_error(AVAudioFile::alloc(), &url).map_err(problem)?;
        let mut pieces = Vec::new();
        let mut left = file.length();
        while left > 0 {
            let piece = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &file.processingFormat(), PIECE)
                .ok_or_else(|| anyhow!("no room for the sound"))?;
            file.readIntoBuffer_error(&piece).map_err(problem)?;
            let count = piece.frameLength();
            if count == 0 {
                break;
            }
            left -= i64::from(count);
            pieces.push(Piece(piece));
        }
        Ok(pieces)
    }
}

/// In the language of this Mac, or else English. Only one that works without the internet.
fn find_recognizer() -> Option<Retained<SFSpeechRecognizer>> {
    let english = ["en-GB", "en-US"].map(|x| NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(x)));
    [NSLocale::currentLocale()].into_iter().chain(english).find_map(|language| {
        // SAFETY: plain calls.
        unsafe {
            let recognizer = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &language)?;
            if !recognizer.supportsOnDeviceRecognition() {
                return None;
            }
            // Its news otherwise has to wait for the page.
            recognizer.setQueue(&NSOperationQueue::new());
            Some(recognizer)
        }
    })
}

/// Asks the user, the first time.
fn may_understand(stopped: &impl Fn() -> bool) -> bool {
    let (to, answer) = channel();
    let block = RcBlock::new(move |status: SFSpeechRecognizerAuthorizationStatus| {
        _ = to.send(status == SFSpeechRecognizerAuthorizationStatus::Authorized);
    });
    // SAFETY: a plain call. Info.plist has the reason that the Mac shows.
    unsafe { SFSpeechRecognizer::requestAuthorization(&block) };
    wait_for(&answer, stopped)
}

fn may_listen(stopped: &impl Fn() -> bool) -> bool {
    let (to, answer) = channel();
    let block = RcBlock::new(move |yes: Bool| {
        _ = to.send(yes.as_bool());
    });
    // SAFETY: as above.
    unsafe { AVAudioApplication::requestRecordPermissionWithCompletionHandler(&block) };
    wait_for(&answer, stopped)
}

fn wait_for(answer: &Receiver<bool>, stopped: &impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while !stopped() && started.elapsed() < ANSWER {
        if let Ok(yes) = answer.recv_timeout(TICK) {
            return yes;
        }
    }
    false
}

fn lock(sound: &Sound) -> std::sync::MutexGuard<'_, Vec<Piece>> {
    sound.lock().unwrap_or_else(PoisonError::into_inner)
}
