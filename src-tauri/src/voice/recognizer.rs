//! Windows' own speech recognition (SAPI), which comes with Windows and needs no internet.
//!
//! It listens twice. First for ordinary language, which is what appears while somebody speaks. When that isn't a name in the
//! playlist, the same sound is compared with only the names that look like it: "keep show" is then heard as "Peep Show".

use std::{
    ffi::c_void,
    path::PathBuf,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        Globalization::GetUserDefaultLangID,
        Media::Speech::*,
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize},
    },
    core::{HSTRING, IUnknown, Interface, PCWSTR, PWSTR, w},
};

use super::{
    Heard, News,
    names::{Names, Phrase, is_as_long, is_breath},
};

/// How long it waits for somebody to begin.
const PATIENCE: Duration = Duration::from_secs(8);
/// Nobody searches for this long. Music or a TV in the room would otherwise keep it going.
const LONGEST: Duration = Duration::from_secs(15);
/// Silence that ends a search, in milliseconds. Windows' own half a second cuts people off while they think of a name.
const PAUSE: i32 = 900;
const ALTERNATES: u32 = 10;
/// How sure it has to be of a name before that replaces what it heard at first. Measured: wrong names reach 0.41.
const SURE: f32 = 0.45;
const ENGLISH: [u16; 2] = [0x809, 0x409];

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

/// What it made of the sound, the best first.
struct Understood {
    texts: Vec<String>,
    sound: Option<ISpStreamFormat>,
}

pub fn listen(input: &Input, names: JoinHandle<Names>, stopped: impl Fn() -> bool, tell: impl Fn(News)) -> Result<Heard> {
    let _com = Com::start()?;
    let Some(engine) = find_engine()? else {
        return Ok(Heard::NotInstalled);
    };
    let ear = Ear::new(&engine)?;
    // SAFETY: plain calls on objects that live as long as `ear`.
    unsafe {
        _ = ear.recognizer.SetPropertyNum(w!("ResponseSpeed"), PAUSE);
        _ = ear.recognizer.SetPropertyNum(w!("ComplexResponseSpeed"), PAUSE);
        ear.grammar.LoadDictation(PCWSTR::null(), SPLO_STATIC)?;
        ear.grammar.SetDictationState(SPRS_ACTIVE)?;
        if open(&ear.recognizer, input).and_then(|()| Ok(ear.recognizer.SetRecoState(SPRST_ACTIVE)?)).is_err() {
            return Ok(Heard::NoMicrophone);
        }
    }
    tell(News::Listening);

    let started = Instant::now();
    let mut so_far = String::new();
    let mut understood = None;
    while !stopped() && started.elapsed() < LONGEST && (!so_far.is_empty() || started.elapsed() < PATIENCE) {
        match ear.wait(Duration::from_millis(50))? {
            Some(Event::Guess(text)) if !text.is_empty() && text != so_far => {
                if !is_breath(&text) {
                    tell(News::Words { text: text.clone() });
                }
                so_far = text;
            }
            Some(Event::Final(result)) => {
                understood = Some(read(&result)?);
                break;
            }
            Some(Event::End) => break,
            // Something was said, but Windows isn't sure what. What it had so far is still better than nothing.
            Some(Event::Unclear) if !is_breath(&so_far) => break,
            Some(Event::Level(level)) => tell(News::Level { level }),
            _ => {}
        }
    }
    // Turns the microphone off, before anything else.
    // SAFETY: as above.
    unsafe {
        _ = ear.recognizer.SetRecoState(SPRST_INACTIVE);
        _ = ear.recognizer.SetInput(None::<&IUnknown>, true);
    }
    if is_breath(&so_far) {
        so_far.clear();
    }
    let understood = understood.unwrap_or_else(|| Understood { texts: vec![so_far], sound: None });
    if understood.texts.iter().all(|x| x.is_empty()) {
        return Ok(Heard::Nothing);
    }
    let names = names.join().unwrap_or_else(|_| Names::new([]));
    Ok(Heard::Search { text: choose(&engine, understood, &names) })
}

/// Prefers names that are in the playlist, but never at any price: people also search for actors and other words.
fn choose(engine: &ISpObjectToken, understood: Understood, names: &Names) -> String {
    let Understood { texts, sound } = understood;
    if let Some(name) = names.find(&texts[0]) {
        return name;
    }
    let phrases = names.find_alike(&texts);
    if let Some(sound) = sound.filter(|_| !phrases.is_empty()) {
        // Without this second time, there is still what was heard at first.
        if let Ok(Some((name, sure))) = compare(engine, &sound, &phrases)
            && sure >= SURE
            && is_as_long(&name, &texts[0])
        {
            return name;
        }
    }
    texts.iter().skip(1).find_map(|x| names.find(x)).unwrap_or_else(|| texts[0].clone())
}

/// Listens to the same sound again, now only for these.
fn compare(engine: &ISpObjectToken, sound: &ISpStreamFormat, phrases: &[Phrase]) -> Result<Option<(String, f32)>> {
    let ear = Ear::new(engine)?;
    // SAFETY: the strings live until the calls return, and Windows copies them.
    unsafe {
        let mut start = SPSTATEHANDLE::default();
        ear.grammar.GetRule(w!("names"), 0, (SPRAF_TopLevel.0 | SPRAF_Active.0) as u32, true, &mut start)?;
        for phrase in phrases {
            // Windows refuses a few, for example without any letter it can pronounce.
            _ = ear.grammar.AddWordTransition(
                start,
                SPSTATEHANDLE::default(),
                &HSTRING::from(phrase.spoken.as_str()),
                w!(" "),
                SPWT_LEXICAL,
                1.0,
                std::ptr::null(),
            );
        }
        ear.grammar.Commit(0)?;
        ear.grammar.SetRuleState(PCWSTR::null(), std::ptr::null_mut(), SPRS_ACTIVE)?;
        ear.recognizer.SetInput(sound, true)?;
        ear.recognizer.SetRecoState(SPRST_ACTIVE)?;
    }
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) {
        match ear.wait(Duration::from_millis(50))? {
            Some(Event::Final(result)) => {
                let text = get_text(&result)?.to_lowercase();
                let name = phrases.iter().find(|x| x.spoken == text).map(|x| x.shown.clone());
                return Ok(name.zip(Some(get_confidence(&result)?)));
            }
            Some(Event::Unclear | Event::End) => break,
            _ => {}
        }
    }
    Ok(None)
}

/// Everything needed to listen once.
struct Ear {
    // Closed in this order.
    grammar: ISpRecoGrammar,
    context: ISpRecoContext,
    recognizer: ISpRecognizer,
}

enum Event {
    Guess(String),
    Final(ISpRecoResult),
    Unclear,
    Level(u32),
    End,
    Other,
}

impl Ear {
    fn new(engine: &ISpObjectToken) -> Result<Self> {
        // SAFETY: plain calls on new objects.
        unsafe {
            let recognizer: ISpRecognizer = CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_ALL)?;
            recognizer.SetRecognizer(engine)?;
            let context = recognizer.CreateRecoContext()?;
            context.SetNotifyWin32Event()?;
            let interest = [
                SPEI_HYPOTHESIS,
                SPEI_RECOGNITION,
                SPEI_FALSE_RECOGNITION,
                SPEI_SR_AUDIO_LEVEL,
                SPEI_END_SR_STREAM,
            ]
            .iter()
            .fold((1 << 30) | (1 << 33), |all: u64, x| all | (1 << x.0));
            context.SetInterest(interest, interest)?;
            context.SetMaxAlternates(ALTERNATES)?;
            context.SetAudioOptions(SPAO_RETAIN_AUDIO, std::ptr::null(), std::ptr::null())?;
            let grammar = context.CreateGrammar(1)?;
            Ok(Self { grammar, context, recognizer })
        }
    }

    /// The next thing that happens, or nothing after this time.
    fn wait(&self, time: Duration) -> Result<Option<Event>> {
        if let Some(event) = self.take()? {
            return Ok(Some(event));
        }
        // SAFETY: a plain call. It also "fails" when nothing happened in time.
        _ = unsafe { self.context.WaitForNotifyEvent(time.as_millis() as u32) };
        self.take()
    }

    fn take(&self) -> Result<Option<Event>> {
        let mut event = SPEVENT::default();
        let mut count = 0;
        // SAFETY: there is room for the one event that is asked for.
        unsafe { self.context.GetEvents(1, &mut event, &mut count)? };
        if count == 0 {
            return Ok(None);
        }
        let kind = SPEVENTENUM(event._bitfield & 0xffff);
        let content = SPEVENTLPARAMTYPE((event._bitfield >> 16) & 0xffff);
        let pointer = event.lParam.0 as *mut c_void;
        let mut result = None;
        if !pointer.is_null() {
            // SAFETY: the event says what the pointer is, and it's ours to clean up.
            unsafe {
                match content {
                    SPET_LPARAM_IS_OBJECT | SPET_LPARAM_IS_TOKEN => {
                        result = IUnknown::from_raw(pointer).cast::<ISpRecoResult>().ok();
                    }
                    SPET_LPARAM_IS_POINTER | SPET_LPARAM_IS_STRING => CoTaskMemFree(Some(pointer)),
                    _ => {}
                }
            }
        }
        Ok(Some(match (kind, result) {
            (SPEI_HYPOTHESIS, Some(result)) => Event::Guess(get_text(&result)?),
            (SPEI_RECOGNITION, Some(result)) => Event::Final(result),
            (SPEI_FALSE_RECOGNITION, _) => Event::Unclear,
            (SPEI_SR_AUDIO_LEVEL, _) => Event::Level(event.wParam.0 as u32),
            (SPEI_END_SR_STREAM, _) => Event::End,
            _ => Event::Other,
        }))
    }
}

fn read(result: &ISpRecoResult) -> Result<Understood> {
    let mut texts = vec![get_text(result)?];
    let mut alternates: Vec<Option<ISpPhraseAlt>> = vec![None; ALTERNATES as usize];
    let mut count = 0;
    // SAFETY: `alternates` has room for as many as it says.
    let sound = unsafe {
        _ = result.GetAlternates(0, SPPR_ALL_ELEMENTS.0 as u32, &mut alternates, &mut count);
        result.GetAudio(0, 0).ok()
    };
    for phrase in alternates.into_iter().flatten() {
        let text = get_text(&phrase)?;
        if !texts.contains(&text) {
            texts.push(text);
        }
    }
    Ok(Understood { texts, sound })
}

fn get_text(phrase: &ISpPhrase) -> Result<String> {
    let mut text = PWSTR::null();
    // SAFETY: Windows makes the text, and it's cleaned up here.
    unsafe {
        phrase.GetText(SPPR_ALL_ELEMENTS.0 as u32, SPPR_ALL_ELEMENTS.0 as u32, true, &mut text, None)?;
        if text.is_null() {
            return Ok(String::new());
        }
        let read = text.to_string();
        CoTaskMemFree(Some(text.0 as *const c_void));
        Ok(read?.trim().to_string())
    }
}

/// From 0 to 1.
fn get_confidence(phrase: &ISpPhrase) -> Result<f32> {
    // SAFETY: Windows makes it, and it's cleaned up here.
    unsafe {
        let details = phrase.GetPhrase()?;
        let confidence = details.as_ref().context("Windows gave no details")?.Base.Rule.SREngineConfidence;
        CoTaskMemFree(Some(details as *const c_void));
        Ok(confidence)
    }
}

fn open(recognizer: &ISpRecognizer, input: &Input) -> Result<()> {
    // SAFETY: plain calls, and the text lives until they return.
    unsafe {
        match input {
            // The one that is chosen in Windows.
            Input::Microphone => {
                let microphone: ISpMMSysAudio = CoCreateInstance(&SpMMAudioIn, None, CLSCTX_ALL)?;
                recognizer.SetInput(&microphone, true)?;
            }
            Input::File(file) => {
                let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL)?;
                stream.BindToFile(&HSTRING::from(file.as_path()), SPFM_OPEN_READONLY, None, None, 0)?;
                recognizer.SetInput(&stream, true)?;
            }
        }
    }
    Ok(())
}

/// In the language of this PC, or else English, or else whatever there is.
fn find_engine() -> Result<Option<ISpObjectToken>> {
    // SAFETY: plain calls, and the texts live until they return.
    unsafe {
        let category: ISpObjectTokenCategory = CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
        category.SetId(SPCAT_RECOGNIZERS, false)?;
        let own = GetUserDefaultLangID();
        let wanted = [own].into_iter().chain(ENGLISH).map(|x| format!("Language={x:x}")).chain([String::new()]);
        for language in wanted {
            let Ok(engines) = category.EnumTokens(&HSTRING::from(language), PCWSTR::null()) else {
                continue;
            };
            let mut engine = None;
            if engines.Next(1, &mut engine, None).is_ok() && engine.is_some() {
                return Ok(engine);
            }
        }
    }
    Ok(None)
}

/// Makes Windows' parts usable on this thread.
struct Com(bool);

impl Com {
    fn start() -> Result<Self> {
        // SAFETY: undone by `drop`, on the same thread.
        let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // Something else already did, in another way. That works too.
        if started == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        started.ok()?;
        Ok(Self(true))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: only after it was started here.
            unsafe { CoUninitialize() };
        }
    }
}
