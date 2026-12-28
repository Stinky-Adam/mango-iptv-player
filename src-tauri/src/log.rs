use chrono::Local;
use std::{fs, sync::LazyLock};

/// Every start of the app makes a new file.
const KEEP: usize = 10;

static USE_LOGGER: LazyLock<bool> = LazyLock::new(|| init_logger());

pub fn log(message: String) {
    if *USE_LOGGER {
        log::error!("{message}");
    } else {
        eprintln!("{message}");
    }
}

fn init_logger() -> bool {
    remove_old();
    let file = match fs::File::create(get_and_create_log_path()) {
        Ok(val) => val,
        Err(e) => {
            eprint!("Failed to create file for logger, {:?}", e);
            return false;
        }
    };
    match simplelog::WriteLogger::init(
        simplelog::LevelFilter::Error,
        simplelog::Config::default(),
        file,
    ) {
        Ok(_) => true,
        Err(e) => {
            eprint!("Failed to init logger, {:?}", e);
            return false;
        }
    }
}

/// The names are dates, so they sort from old to new.
fn remove_old() {
    let Ok(folder) = crate::app_dirs::project_dirs().map(|x| x.cache_dir().join("logs")) else {
        return;
    };
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|x| x.path());
    let mut logs: Vec<_> = files.filter(|x| x.extension().is_some_and(|x| x == "log")).collect();
    logs.sort();
    for old in logs.iter().rev().skip(KEEP - 1) {
        _ = fs::remove_file(old);
    }
}

fn get_and_create_log_path() -> String {
    let mut path = crate::app_dirs::project_dirs()
        .unwrap()
        .cache_dir()
        .to_owned();
    path.push("logs");
    if !path.exists() {
        std::fs::create_dir_all(&path).unwrap();
    }
    path.push(get_log_name());
    return path.to_string_lossy().to_string();
}

fn get_log_name() -> String {
    let current_time = Local::now();
    let formatted_time = current_time.format("%Y-%m-%d-%H-%M-%S").to_string();
    format!("{formatted_time}.log")
}
