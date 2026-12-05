use hashtag_alert::{
    config::Settings,
    database::Supabase,
    monitor::Monitor,
    telegram::{Poller, Telegram},
    tiktok::Scraper,
};
use std::{
    error::Error,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{oneshot, watch};

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::max_level() && metadata.target().starts_with("hashtag_alert")
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!("{} {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}

struct App {
    settings: Settings,
    db: Supabase,
    telegram: Telegram,
    scraper: Scraper,
}

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let settings = Settings::from_env()?;
    let level = match settings.log_level.trim().to_ascii_uppercase().as_str() {
        "WARNING" => log::LevelFilter::Warn,
        "CRITICAL" | "FATAL" => log::LevelFilter::Off,
        "NOTSET" => log::LevelFilter::Trace,
        value => value.parse().map_err(|_| "Invalid LOG_LEVEL")?,
    };
    log::set_logger(&StderrLogger).map_err(|_| "Could not initialize logging")?;
    log::set_max_level(level);
    let telegram = match std::env::var("TELEGRAM_API_BASE_URL") {
        Ok(base) => Telegram::with_base_url(&base, &settings.telegram_bot_token)?,
        Err(_) => Telegram::new(&settings.telegram_bot_token)?,
    };
    let app = Arc::new(App {
        db: Supabase::new(&settings.supabase_url, &settings.supabase_key)?,
        telegram,
        scraper: std::env::var("TIKTOK_ORIGIN")
            .map(|origin| Scraper::with_origin(&origin))
            .unwrap_or_default()
            .with_max_retries(settings.tiktok_max_retries),
        settings,
    });
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(run(app));
    runtime.shutdown_timeout(Duration::from_secs(20));
    result
}

async fn run(app: Arc<App>) -> Result<(), Box<dyn Error + Send + Sync>> {
    let (stop, receiver) = watch::channel(false);
    let (ready, ready_receiver) = oneshot::channel();
    let polling_stopped = Arc::new(AtomicBool::new(false));
    let worker_stop = polling_stopped.clone();
    let bot = app.clone();
    let mut polling = tokio::task::spawn_blocking(move || poll(&bot, &worker_stop, ready));
    let monitor_stop = polling_stopped.clone();
    let _monitoring = tokio::spawn(async move {
        if ready_receiver.await.is_ok() {
            monitor(app, receiver, monitor_stop).await;
        }
    });

    let result = tokio::select! {
        result = shutdown_signal() => result.map_err(Into::into),
        result = &mut polling => match result {
            Ok(result) => result,
            Err(error) => Err(error.into()),
        },
    };
    polling_stopped.store(true, Ordering::Relaxed);
    let _ = stop.send(true);
    result
}

fn poll(
    app: &App,
    stop: &AtomicBool,
    ready: oneshot::Sender<()>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let username = Poller::bot_name(&app.telegram)?;
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut poller = Poller::start(&app.db, &app.telegram, &username)?;
    if ready.send(()).is_err() {
        return Ok(());
    }
    log::info!("Hashtag Alert Telegram polling started");
    while !stop.load(Ordering::Relaxed) {
        if let Err(error) = poller.poll_once(10) {
            log::warn!("Telegram polling failed: {error}");
            std::thread::park_timeout(Duration::from_secs(5));
        }
    }
    Ok(())
}

async fn monitor(app: Arc<App>, mut stop: watch::Receiver<bool>, stopping: Arc<AtomicBool>) {
    loop {
        if *stop.borrow() {
            break;
        }
        let worker = app.clone();
        let stopping = stopping.clone();
        let cycle = tokio::task::spawn_blocking(move || {
            Monitor {
                settings: &worker.settings,
                db: &worker.db,
                scraper: &worker.scraper,
                telegram: &worker.telegram,
            }
            .check_all_until(|| stopping.load(Ordering::Relaxed))
        });
        let wait = tokio::select! {
            _ = stop.changed() => break,
            result = cycle => match result {
                Ok(Ok(count)) => {
                    log::info!("Monitoring cycle complete: {count} new posts");
                    app.settings.monitor_interval
                }
                Ok(Err(error)) => {
                    log::error!("Monitoring cycle failed: {error}");
                    Duration::from_secs(60)
                }
                Err(error) => {
                    log::error!("Monitoring worker failed: {error}");
                    Duration::from_secs(60)
                }
            }
        };
        tokio::select! {
            _ = stop.changed() => break,
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = terminate.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await
    }
}
