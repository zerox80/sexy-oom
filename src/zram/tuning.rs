//! Kernel values that fit a swap in RAM. They are set once, right after sexy-oom has
//! set up the zram swap, and hold until the next restart of the machine.

use super::device::put;
use crate::metrics::Kernel;
use crate::read;

/// Name under /proc/sys/vm and the values to try, the best one first.
/// - swappiness: swapping to zram is cheap, so the kernel may prefer it to dropping
///   file pages. Kernels before 5.8 take 100 at most.
/// - page-cluster 0: no read-ahead from swap. In zram neighbours are not faster to get.
/// - watermark boost off and a wider watermark scale: the kernel starts to make room
///   earlier and in smaller steps, instead of late and all at once.
const VALUES: [(&str, &[&str]); 4] = [
    ("swappiness", &["180", "100"]),
    ("page-cluster", &["0"]),
    ("watermark_boost_factor", &["0"]),
    ("watermark_scale_factor", &["125"]),
];

/// Returns what was set, like "swappiness 180", and the names the kernel refused.
pub(super) fn apply(kernel: &Kernel) -> (Vec<String>, Vec<&'static str>) {
    let vm = kernel.proc.join("sys/vm");
    let mut set = Vec::new();
    let mut refused = Vec::new();
    for (name, tries) in VALUES {
        match tries.iter().find(|v| put(&vm.join(name), v).is_ok()) {
            Some(value) => set.push(format!("{name} {value}")),
            None => refused.push(name),
        }
    }
    (set, refused)
}

/// Switches zswap off if it is on. Returns whether that happened.
pub(super) fn zswap_off(kernel: &Kernel) -> bool {
    let switch = kernel.sys.join("module/zswap/parameters/enabled");
    read(&switch).is_ok_and(|v| matches!(v.as_str(), "Y" | "y" | "1")) && put(&switch, "N").is_ok()
}
