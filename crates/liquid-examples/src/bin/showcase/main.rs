//! The liquid showcase: one mode per use case, in a window or saved as frames.
//!
//! ```text
//! cargo run --release -p liquid-examples --bin showcase
//! cargo run --release -p liquid-examples --bin showcase -- --dump lake
//! ```
//!
//! Navigation: click the view to capture the mouse, then move it to look
//! around; Escape lets it go. W, A, S and D move, E and Q go up and down.

mod app;
mod clock;
mod dump;
mod model;
mod modes;
mod moored;
mod ship;
mod stage;

use std::path::PathBuf;

use modes::ModeId;

const USAGE: &str = "\
usage: showcase [--dump <mode> [options]]

With no arguments, opens the showcase window.

  --dump <mode>    save <mode>'s frames as PNG files instead of opening a window
  --frames <n>     how many frames to save (default 180, three seconds)
  --dir <path>     where to save them (default dump/<mode>)
  --size <w>x<h>   frame size in pixels (default 1280x720)
  --view <name>    camera framing: home, shore, wade, ripples, ripples-ball, close, under, waterline, ocean, ocean-low, ocean-high, coast, coast-low, coast-high, walk-lake or walk-lake-sun (default: the mode's own)
  --sweep <rad>    how far the camera turns each second (default 0.15)
  --set <k>=<v>    a mode setting, such as preset=choppy or boat=off; repeatable
  --direct         draw on the LDR path, with no HDR pipeline
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        if let Err(e) = app::run() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    match parse(&args) {
        Ok(opts) => {
            if let Err(e) = dump::run(&opts) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}\n");
            }
            eprint!("{USAGE}");
            let names: Vec<_> = ModeId::ALL.iter().map(|m| m.name()).collect();
            eprintln!("\nmodes: {}", names.join(", "));
            std::process::exit(if e.is_empty() { 0 } else { 2 });
        }
    }
}

/// Parse the dump options. An empty error means help was asked for.
fn parse(args: &[String]) -> Result<dump::DumpOptions, String> {
    let mut mode = None;
    let mut frames = 180;
    let mut dir = None;
    let mut size = [1280, 720];
    let mut view = None;
    let mut sweep = 0.15;
    let mut options = Vec::new();
    let mut direct = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "-h" | "--help" => return Err(String::new()),
            "--dump" => {
                let name = value()?;
                mode = Some(ModeId::from_name(&name).ok_or(format!("no mode called {name}"))?);
            }
            "--frames" => frames = value()?.parse().map_err(|_| "--frames takes a number")?,
            "--dir" => dir = Some(PathBuf::from(value()?)),
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or("--size takes <w>x<h>")?;
                size = [
                    w.parse().map_err(|_| "--size takes <w>x<h>")?,
                    h.parse().map_err(|_| "--size takes <w>x<h>")?,
                ];
            }
            "--view" => {
                let name = value()?;
                view = Some(stage::View::from_name(&name).ok_or(format!("no view called {name}"))?);
            }
            "--direct" => direct = true,
            "--sweep" => sweep = value()?.parse().map_err(|_| "--sweep takes a number")?,
            "--set" => {
                let v = value()?;
                let (k, v) = v.split_once('=').ok_or("--set takes <key>=<value>")?;
                options.push((k.to_string(), v.to_string()));
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    let mode = mode.ok_or("--dump <mode> is required with options")?;
    Ok(dump::DumpOptions {
        mode,
        frames,
        dir: dir.unwrap_or_else(|| PathBuf::from("dump").join(mode.name())),
        size,
        view: view.unwrap_or(mode.view()),
        sweep,
        options,
        direct,
    })
}
