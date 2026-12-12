//! Measures how long edits take to show up, in any project:
//!
//! ```sh
//! cargo run --release -p texio-realtime --example latency -- path/to/main.tex path/to/chapter.tex
//! ```
//!
//! The chapter is "typed into" at several places; nothing is written to the project.

#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use texio_realtime::{Event, Session};

    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [main, chapter] = &args[..] else {
        return Err("usage: latency <main.tex> <chapter.tex>".into());
    };
    let (main, chapter) = (std::path::absolute(main)?, std::path::absolute(chapter)?);
    let dir = main.parent().ok_or("main has no folder")?;
    let cache = std::env::temp_dir().join(format!("texio-latency-{}", std::process::id()));
    let (session, events) = Session::start(&main, dir, Some(dir), &cache)?;

    // (time of the first page that changed, if any; time until the engine was done)
    let wait = |start: Instant| -> Result<_, String> {
        let mut first = None;
        let mut pages = 0;
        loop {
            match events.recv_timeout(Duration::from_secs(120)) {
                Ok(Event::PagesChanged(changed)) => {
                    first.get_or_insert((start.elapsed(), changed[0].index));
                }
                Ok(Event::PageCount(n)) => pages = n,
                Ok(Event::Finished { complete }) => {
                    if !complete {
                        println!("  (the engine crashed)");
                    }
                    let done = start.elapsed();
                    // pages that are still being rendered
                    while first.is_none() {
                        match events.recv_timeout(Duration::from_secs(2)) {
                            Ok(Event::PagesChanged(changed)) => {
                                first = Some((start.elapsed(), changed[0].index));
                            }
                            Ok(_) => {}
                            Err(_) => break,
                        }
                    }
                    return Ok((first, done, pages));
                }
                Ok(Event::Log(_)) => {}
                Ok(Event::Fatal(e)) => return Err(e),
                Err(e) => return Err(e.to_string()),
            }
        }
    };

    let start = Instant::now();
    let (first, done, pages) = wait(start)?;
    println!("first page {first:?}, whole document {done:?}, {pages} pages");
    // all pages rendered
    while events.recv_timeout(Duration::from_secs(3)).is_ok() {}

    let text = std::fs::read_to_string(&chapter)?;
    // long lines that start with a letter are probably plain text
    let mut offset = 0;
    let mut places = Vec::new();
    for line in text.split_inclusive('\n') {
        if line.len() > 60 && line.starts_with(|c: char| c.is_alphabetic()) && !line.contains('&') {
            places.push(offset + line.find(' ').unwrap_or(0));
        }
        offset += line.len();
    }
    let step = places.len().div_ceil(6).max(1);
    let mut latencies = Vec::new();
    for place in places.into_iter().step_by(step) {
        // Find the page that belongs to the place: the reader looks at it.
        let mut edited = text.clone();
        edited.insert_str(place, " typed");
        session.update_buffer(&chapter, edited);
        if let (Some((_, page)), ..) = wait(Instant::now())? {
            session.set_visible(page..page + 1);
        }
        session.update_buffer(&chapter, text.as_str());
        wait(Instant::now())?;
        std::thread::sleep(Duration::from_millis(1500));
        while events.try_recv().is_ok() {}

        let mut edited = text.clone();
        print!("edit at byte {place}:");
        for (i, c) in "typing".char_indices() {
            edited.insert(place + i, c);
            let start = Instant::now();
            session.update_buffer(&chapter, edited.as_str());
            let (first, done, _) = wait(start)?;
            match first {
                Some((t, page)) => {
                    print!(
                        " {}ms(p{}, all {}ms)",
                        t.as_millis(),
                        page + 1,
                        done.as_millis()
                    );
                    latencies.push((i, t));
                }
                None => print!(" -"),
            }
            std::thread::sleep(Duration::from_millis(250));
            while events.try_recv().is_ok() {}
        }
        println!();
        session.update_buffer(&chapter, text.as_str());
        wait(Instant::now())?;
        std::thread::sleep(Duration::from_secs(1));
        while events.try_recv().is_ok() {}
    }
    for (what, first) in [("first edit in a place", true), ("further edits", false)] {
        let mut t: Vec<Duration> = latencies
            .iter()
            .filter(|(i, _)| (*i == 0) == first)
            .map(|(_, t)| *t)
            .collect();
        t.sort();
        if let (Some(median), Some(max)) = (t.get(t.len() / 2), t.last()) {
            println!("{what}: median {median:?}, max {max:?} ({} edits)", t.len());
        }
    }
    drop(session);
    std::fs::remove_dir_all(&cache)?;
    Ok(())
}
