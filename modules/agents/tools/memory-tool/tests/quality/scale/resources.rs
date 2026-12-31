use std::path::Path;

use anyhow::{Context, Result, ensure};

pub(super) fn disk(path: &Path) -> Result<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: statvfs receives a terminated path and an owned writable structure.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let status = unsafe { libc::statvfs(path.as_ptr(), &mut stat) };
    ensure!(
        status == 0,
        "disk space probe: {}",
        std::io::Error::last_os_error()
    );
    let unit = stat.f_frsize as u64;
    Ok((unit * stat.f_blocks as u64, unit * stat.f_bavail as u64))
}

pub(super) fn budget(available: u64, settings: &super::EvaluationScaleSettings) -> Result<u64> {
    budget_with(available, settings, settings.index_allowance)
}

pub(super) fn budget_with(
    available: u64,
    settings: &super::EvaluationScaleSettings,
    allowance: f64,
) -> Result<u64> {
    ensure!(
        allowance.is_finite() && allowance > 0.0,
        "finite positive index allowance"
    );
    ensure!(
        available > settings.reserve_bytes,
        "insufficient disk space above the reserve"
    );
    let source = ((available - settings.reserve_bytes) as f64 * settings.available_fraction
        / (1.0 + allowance)) as u64;
    Ok(settings
        .maximum_source_bytes
        .map_or(source, |cap| source.min(cap)))
}

pub(super) fn sizes(path: &Path) -> Result<(u64, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let mut count = 0;
    let mut bytes = 0;
    let mut allocated = 0;
    for entry in std::fs::read_dir(path).with_context(|| format!("measure {}", path.display()))? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.is_dir() {
            let (c, b, a) = sizes(&entry.path())?;
            count += c;
            bytes += b;
            allocated += a;
        } else if meta.is_file() {
            count += 1;
            bytes += meta.len();
            allocated += meta.blocks() * 512;
        }
    }
    Ok((count, bytes, allocated))
}

pub(super) fn peak_rss() -> Result<u64> {
    // SAFETY: getrusage writes only into this owned structure.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: RUSAGE_SELF describes this process and usage is writable.
    let status = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    ensure!(
        status == 0,
        "resource usage probe: {}",
        std::io::Error::last_os_error()
    );
    let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    Ok(usage.ru_maxrss as u64 * unit)
}

pub(super) fn process_reads() -> Result<Option<u64>> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/io")?;
        let value = text
            .lines()
            .find_map(|line| line.strip_prefix("rchar: "))
            .context("process read counter is absent")?;
        Ok(Some(value.trim().parse()?))
    }
    #[cfg(not(target_os = "linux"))]
    Ok(None)
}

pub(in crate::quality) fn latency(
    operation: &str,
    mut values: Vec<u64>,
) -> link_memory_tool::cli::EvaluationScaleLatency {
    assert!(!values.is_empty());
    values.sort_unstable();
    let p95 = (values.len() * 95).div_ceil(100) - 1;
    link_memory_tool::cli::EvaluationScaleLatency {
        operation: operation.to_string(),
        count: values.len() as u64,
        median_us: if values.len().is_multiple_of(2) {
            let upper = values.len() / 2;
            values[upper - 1] + (values[upper] - values[upper - 1]) / 2
        } else {
            values[values.len() / 2]
        },
        p95_us: values[p95],
    }
}

#[test]
fn a_source_budget_reserves_index_growth_and_free_space() {
    let mut settings = super::settings();
    let available = settings.reserve_bytes * 4;
    let source = budget(available, &settings).unwrap();
    assert!(
        source + (source as f64 * settings.index_allowance) as u64
            <= available - settings.reserve_bytes
    );
    settings.maximum_source_bytes = Some(source / 2);
    assert_eq!(budget(available, &settings).unwrap(), source / 2);
    assert!(budget(settings.reserve_bytes, &settings).is_err());
}
