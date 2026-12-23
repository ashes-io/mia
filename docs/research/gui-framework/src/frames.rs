//! Prints one line of frame statistics per second in which frames were drawn.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    App,
    profiler::{FrameEvent, FrameTimingCollector, set_trace_enabled},
};

/// Starts reporting if `SPIKE_FRAMES` is set.
///
/// `stall_max` is how late a 5 ms main-thread timer fired, i.e. the longest time
/// in that second during which the interface could not react.
pub fn report(cx: &mut App) {
    if std::env::var_os("SPIKE_FRAMES").is_none() {
        return;
    }
    let stall = Rc::new(Cell::new(Duration::ZERO));
    let probe = stall.clone();
    cx.spawn(async move |cx| {
        loop {
            let asked = Instant::now();
            cx.background_executor().timer(Duration::from_millis(5)).await;
            let late = asked.elapsed().saturating_sub(Duration::from_millis(5));
            probe.set(probe.get().max(late));
        }
    })
    .detach();
    set_trace_enabled(true);
    let mut collector = FrameTimingCollector::new();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let mut presented = 0;
            let mut draws = Vec::new();
            for event in collector.collect_unseen() {
                match event {
                    FrameEvent::Draw(timing) => draws.push(timing.draw_duration()),
                    FrameEvent::Present(_) => presented += 1,
                }
            }
            let stall = stall.replace(Duration::ZERO);
            if let Some(max) = draws.iter().max().copied() {
                draws.sort();
                println!(
                    "frames drawn={} presented={presented} draw_median={:.1}ms draw_max={:.1}ms stall_max={:.1}ms",
                    draws.len(),
                    draws[draws.len() / 2].as_secs_f64() * 1e3,
                    max.as_secs_f64() * 1e3,
                    stall.as_secs_f64() * 1e3,
                );
            }
        }
    })
    .detach();
}
