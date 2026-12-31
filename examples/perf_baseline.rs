//! Repeatable CPU-side measurements; use tools/measure_performance.py to run.

use std::{fs, hint::black_box, io, path::PathBuf, time::Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use serde::Serialize;
use tuif::{app::AppState, fs::query, tui};

#[derive(Serialize)]
struct Metric {
    name: String,
    samples_ms: Vec<f64>,
    median_ms: f64,
    p95_ms: f64,
}

fn measure<T>(
    name: &str,
    count: usize,
    mut action: impl FnMut() -> io::Result<T>,
) -> io::Result<Metric> {
    measure_prepared(name, count, || (), |()| action())
}

fn measure_prepared<S, T>(
    name: &str,
    count: usize,
    mut setup: impl FnMut() -> S,
    mut action: impl FnMut(S) -> io::Result<T>,
) -> io::Result<Metric> {
    for _ in 0..2 {
        black_box(action(setup())?);
    }
    let mut samples = Vec::with_capacity(count);
    for _ in 0..count {
        let input = setup();
        let start = Instant::now();
        let value = action(input)?;
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
        black_box(value);
    }
    let mut sorted = samples.clone();
    sorted.sort_by(f64::total_cmp);
    Ok(Metric {
        name: name.to_string(),
        median_ms: (sorted[(count - 1) / 2] + sorted[count / 2]) / 2.0,
        p95_ms: sorted[(count * 95).div_ceil(100) - 1],
        samples_ms: samples,
    })
}

#[derive(Serialize)]
struct Report {
    entries: usize,
    viewport: [u16; 2],
    warmups: usize,
    metrics: Vec<Metric>,
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err(io::Error::other(
            "Usage: perf_baseline.exe FIXTURE_DIR OUTPUT.toml",
        ));
    }
    let root = PathBuf::from(&args[0]);
    let output = PathBuf::from(&args[1]);
    if !root.is_absolute() || !output.is_absolute() {
        return Err(io::Error::other(
            "Fixture and output paths must be absolute",
        ));
    }
    let parent = output
        .parent()
        .ok_or_else(|| io::Error::other("Missing output directory"))?;
    let config = parent.join("core-appdata").join("tuif");
    fs::create_dir_all(&config)?;
    fs::write(config.join("config.toml"), "[layout]\nicons = 'ascii'\n")?;
    // This standalone process never reads or writes the developer's settings.
    std::env::set_var("APPDATA", parent.join("core-appdata"));
    std::env::remove_var("TUIF_CONFIG_DIR");
    let count = query::fs_list_dir_with_options(&root, false, "name", "asc", false, true)?.len();
    let mut metrics = vec![measure("list_metadata_natural_sort", 20, || {
        query::fs_list_dir_with_options(&root, false, "name", "asc", false, true)
    })?];
    metrics.push(measure("read_dir_metadata_only", 20, || {
        fs::read_dir(&root)?.try_fold(0, |count, item| {
            black_box(item?.metadata()?);
            Ok(count + 1)
        })
    })?);
    metrics.push(measure("read_dir_file_type_only", 20, || {
        fs::read_dir(&root)?.try_fold(0, |count, item| {
            black_box(item?.file_type()?);
            Ok(count + 1)
        })
    })?);
    // Deterministic mixed order, identical before/after. Cloning is outside
    // the timer so sorting can be separated from enumeration and allocation.
    let mut unsorted = query::fs_list_dir(&root, false, "name", "asc")?;
    let mut seed = 0x1234_5678_u64;
    for i in (1..unsorted.len()).rev() {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        unsorted.swap(i, (seed as usize) % (i + 1));
    }
    for natural in [false, true] {
        let name = if natural {
            "sort_natural_only"
        } else {
            "sort_name_only"
        };
        metrics.push(measure_prepared(
            name,
            20,
            || unsorted.clone(),
            |mut entries| {
                query::sort_entries_with_options(&mut entries, "name", "asc", false, natural);
                Ok(entries)
            },
        )?);
    }
    metrics.push(measure("app_state_initialization", 20, || {
        let app = AppState::new(root.clone());
        if app.entries.len() != count {
            return Err(io::Error::other("Initialization did not load the fixture"));
        }
        Ok(app)
    })?);

    let mut app = AppState::new(root);
    app.update_viewport_size(120, 28);
    // Clearing and rebuilding are deliberately separate to exclude cache-drop
    // time from the cold traversal; reload_with_tree still includes both.
    for _ in 0..2 {
        app.tree_children_cache.clear();
        app.rebuild_tree();
    }
    let mut tree_samples = Vec::new();
    for _ in 0..20 {
        app.tree_children_cache.clear();
        let start = Instant::now();
        app.rebuild_tree();
        tree_samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    let mut sorted = tree_samples.clone();
    sorted.sort_by(f64::total_cmp);
    metrics.push(Metric {
        name: "tree_rebuild_cold_cache".to_string(),
        samples_ms: tree_samples,
        median_ms: (sorted[9] + sorted[10]) / 2.0,
        p95_ms: sorted[18],
    });
    metrics.push(measure("tree_rebuild_cached", 20, || {
        app.rebuild_tree();
        Ok(())
    })?);
    metrics.push(measure("reload_with_tree", 20, || {
        app.reload_dir();
        if app.entries.len() != count {
            return Err(io::Error::other("Reload did not load the fixture"));
        }
        Ok(())
    })?);
    let mut terminal = Terminal::new(TestBackend::new(120, 28))?;
    metrics.push(measure("headless_unchanged_frame", 200, || {
        terminal.draw(|frame| tui::draw(frame, &app))?;
        Ok(())
    })?);
    metrics.push(measure("headless_cursor_key_and_frame", 200, || {
        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        terminal.draw(|frame| tui::draw(frame, &app))?;
        Ok(())
    })?);
    metrics.push(measure("substring_search_and_headless_frame", 100, || {
        app.search_query = "日本語".to_string();
        app.apply_filter();
        terminal.draw(|frame| tui::draw(frame, &app))?;
        Ok(())
    })?);
    let report = Report {
        entries: count,
        viewport: [120, 28],
        warmups: 2,
        metrics,
    };
    let text = toml::to_string_pretty(&report).map_err(io::Error::other)?;
    fs::write(output, text)
}
