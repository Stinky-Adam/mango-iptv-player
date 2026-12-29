use std::{cell::RefCell, path::PathBuf, time::Instant};

use super::{
    Heard, News,
    names::Names,
    recognizer::{Input, listen},
};

/// Plays recordings to it, called "what is said.wav", in the folder `MANGOIPTV_VOICE_FILES`. `titles.txt` in there has the names
/// of a playlist. `scripts/voice-recordings.ps1` makes them.
#[test]
#[ignore]
fn test_recordings() {
    let folder = PathBuf::from(std::env::var("MANGOIPTV_VOICE_FILES").unwrap());
    let titles = std::fs::read_to_string(folder.join("titles.txt")).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|x| x.unwrap().path())
        .filter(|x| x.extension().is_some_and(|x| x == "wav"))
        .collect();
    files.sort();
    let mut right = 0;
    let count = files.len();
    for file in files {
        let said = file.file_stem().unwrap().to_string_lossy().split('_').next().unwrap().to_string();
        let titles: Vec<String> = titles.lines().map(String::from).collect();
        let started = Instant::now();
        let guesses = RefCell::new(Vec::new());
        let heard = listen(&Input::File(file.clone()), std::thread::spawn(move || Names::new(titles)), || false, |x| {
            if let News::Words { text } = x {
                guesses.borrow_mut().push(text);
            }
        })
        .unwrap();
        let Heard::Search { text } = heard else {
            println!("     {said}: {heard:?}");
            continue;
        };
        let same = |x: &str| Names::new([said.clone()]).find(x).is_some_and(|x| x.len() == said.len());
        right += usize::from(same(&text));
        println!(
            "{} {said} => {text} [{}] {} ms",
            if same(&text) { "  ok" } else { "  NO" },
            guesses.borrow().join(" | "),
            started.elapsed().as_millis()
        );
    }
    println!("{right} of {count}");
}
