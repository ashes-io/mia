//! Processor time of a process tree, and percentiles.

use std::collections::HashMap;

/// Seconds used by `root` and all its descendants; `0` means this process alone.
pub fn cpu_seconds(root: u32) -> f64 {
    let ticks = |stat: &str| -> Option<(u32, f64)> {
        let fields: Vec<&str> = stat.rsplit_once(") ")?.1.split(' ').collect();
        Some((
            fields.get(1)?.parse().ok()?,
            fields.get(11)?.parse::<f64>().ok()? + fields.get(12)?.parse::<f64>().ok()?,
        ))
    };
    let own = || {
        std::fs::read_to_string("/proc/self/stat")
            .ok()
            .and_then(|stat| ticks(&stat))
            .map_or(0.0, |(_, used)| used)
    };
    // SAFETY: sysconf has no preconditions.
    let per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    if root == 0 {
        return own() / per_second;
    }
    let processes: HashMap<u32, (u32, f64)> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_str()?.parse().ok()?;
            Some((
                id,
                ticks(&std::fs::read_to_string(entry.path().join("stat")).ok()?)?,
            ))
        })
        .collect();
    let descends = |mut id: u32| {
        while id > 1 && id != root {
            id = processes.get(&id).map_or(0, |(parent, _)| *parent);
        }
        id == root
    };
    processes
        .iter()
        .filter(|(id, _)| descends(**id))
        .map(|(_, (_, used))| used)
        .sum::<f64>()
        / per_second
}

/// Missing measurements are `NaN` and sort last, so they show up in the high percentiles.
pub fn percentile(values: &mut [f64], at: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values
        .get(((values.len() as f64 - 1.0) * at).round() as usize)
        .copied()
        .unwrap_or(f64::NAN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_measurements_raise_the_high_percentile_only() {
        let mut values = [3.0, f64::NAN, 1.0, 2.0];
        assert_eq!(percentile(&mut values, 0.5), 3.0);
        assert!(percentile(&mut values, 1.0).is_nan());
    }

    #[test]
    fn this_process_uses_processor_time() {
        let begun = std::time::Instant::now();
        while begun.elapsed().as_millis() < 60 {}
        assert!(cpu_seconds(0) > 0.0);
        assert!(cpu_seconds(std::process::id()) >= cpu_seconds(0) * 0.5);
    }
}
