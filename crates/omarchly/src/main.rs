//! Omarchly: an AI meeting copilot overlay for Omarchy and Hyprland.
//!
//! One instance runs the overlay. Every later `omarchly <command>` is a
//! GApplication remote that forwards its arguments to that instance and
//! exits, which is what Hyprland keybindings call.

mod ai;
mod capture;
mod creds;
mod dashboard;
mod doctor;
mod drag;
mod engine;
mod files;
mod hyprland;
mod layer_shell;
mod model_picker;
mod offline;
mod palette;
mod paths;
mod pictures;
mod screenshot;
mod stt;
mod tray;
mod ui;
mod updates;

use gtk::glib::{self, ExitCode};
use gtk::prelude::*;
use omarchly_core::cli::{self, Command, Local};
use std::cell::RefCell;
use std::rc::Rc;

fn run_local(local: Local) -> ExitCode {
    match local {
        Local::Help => print!("{}", cli::HELP),
        Local::Version => println!("omarchly {}", env!("CARGO_PKG_VERSION")),
        Local::ConfigPath => println!("{}", paths::config_file().display()),
        Local::Doctor => return doctor::run(),
    }
    ExitCode::SUCCESS
}

/// The overlay process: the tokio runtime, the engine and the GTK overlay,
/// created when the first command arrives.
struct Overlay {
    ui: Rc<ui::Ui>,
    runtime: tokio::runtime::Runtime,
}

fn start_overlay(app: &gtk::Application) -> Overlay {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("omarchly-engine")
        .enable_all()
        .build()
        .expect("tokio runtime");
    let (cmd_tx, cmd_rx) = async_channel::unbounded();
    let (ui_tx, ui_rx) = async_channel::unbounded();
    let (tray_tx, tray_rx) = tokio::sync::watch::channel(None);
    let ui = ui::Ui::new(app, cmd_tx, tray_tx);
    let (stop_tx, stop_rx) = async_channel::bounded(1);
    runtime.spawn(quit_when_told(stop_tx));
    let u = ui.clone();
    glib::spawn_future_local(async move {
        if stop_rx.recv().await.is_ok() {
            u.quit();
        }
    });
    let (engine, channels) = {
        let _inside = runtime.enter();
        engine::Engine::new(ui_tx)
    };
    runtime.spawn(engine.run(cmd_rx, channels));
    let (pick_tx, pick_rx) = async_channel::unbounded();
    runtime.spawn(tray::run(tray_rx, pick_tx));
    let picked = ui.clone();
    glib::spawn_future_local(async move {
        while let Ok(command) = pick_rx.recv().await {
            picked.dispatch(command, false);
        }
    });
    let receiver = ui.clone();
    glib::spawn_future_local(async move {
        while let Ok(ev) = ui_rx.recv().await {
            receiver.on_event(ev);
        }
    });
    Overlay { ui, runtime }
}

fn handle_command_line(slot: &RefCell<Option<Overlay>>, app: &gtk::Application, cmdline: &gio::ApplicationCommandLine) -> ExitCode {
    let argv: Vec<String> = cmdline.arguments().iter().map(|a| a.to_string_lossy().into_owned()).collect();
    let mut rest: &[String] = argv.get(1..).unwrap_or(&[]);
    if rest.first().map(String::as_str) == Some("--") {
        rest = &rest[1..];
    }
    let parsed = cli::parse(rest);
    if slot.borrow().is_none() {
        let overlay = start_overlay(app);
        *slot.borrow_mut() = Some(overlay);
    }
    let ui = match slot.borrow().as_ref() {
        Some(o) => o.ui.clone(),
        None => return ExitCode::FAILURE,
    };
    match parsed {
        Ok(Ok(inv)) => {
            if let Some(out) = ui.dispatch(inv.command, inv.background) {
                cmdline.print_literal(&out);
            }
            ExitCode::SUCCESS
        }
        Ok(Err(Local::Help)) => {
            cmdline.print_literal(cli::HELP);
            ExitCode::SUCCESS
        }
        Ok(Err(_)) => {
            cmdline.printerr_literal("omarchly: run doctor, config-path and --version directly in a terminal.\n");
            ExitCode::from(2)
        }
        Err(e) => {
            cmdline.printerr_literal(&format!("omarchly: {e}\n"));
            ExitCode::from(2)
        }
    }
}

/// Logging out or shutting down ends programs with a signal. Quits the usual
/// way then, so the session is saved.
async fn quit_when_told(stop: async_channel::Sender<()>) {
    use tokio::signal::unix::{signal, SignalKind};
    let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt()), signal(SignalKind::hangup())) else { return };
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
        _ = hup.recv() => {}
    }
    let _ = stop.send(()).await;
    // If the overlay hangs, end anyway.
    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
    std::process::exit(1);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let invocation = match cli::parse(&args[1..]) {
        Err(e) => {
            eprintln!("omarchly: {e}");
            return ExitCode::from(2);
        }
        Ok(Err(local)) => return run_local(local),
        Ok(Ok(inv)) => inv,
    };
    // Arguments after "--" reach our handler without GLib's own option
    // parsing getting in the way (--background, --region).
    let mut forward = vec![args[0].clone(), "--".to_string()];
    forward.extend(args[1..].iter().cloned());

    let app = gtk::Application::builder()
        .application_id(omarchly_core::APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    // Connected before register(): the primary instance handles command
    // lines, its own included, and builds the overlay on the first one.
    let slot: Rc<RefCell<Option<Overlay>>> = Rc::new(RefCell::new(None));
    let s = slot.clone();
    app.connect_command_line(move |app, cmdline| handle_command_line(&s, app, cmdline));

    if let Err(e) = app.register(None::<&gio::Cancellable>) {
        eprintln!("omarchly: can't register with the session bus: {e}");
        return ExitCode::FAILURE;
    }
    if app.is_remote() {
        // Forward to the running overlay; it prints `status` for us.
        return app.run_with_args(&forward);
    }
    match invocation.command {
        Command::Status => {
            println!("{{\"running\":false}}");
            return ExitCode::SUCCESS;
        }
        Command::Hide | Command::Quit | Command::Stop => return ExitCode::SUCCESS,
        _ => {}
    }

    let code = app.run_with_args(&forward);
    let overlay = slot.borrow_mut().take();
    if let Some(overlay) = overlay {
        drop(overlay.ui);
        overlay.runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    }
    code
}
