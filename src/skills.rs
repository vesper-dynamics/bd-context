//! Small inert guides. Only the winning section enters a request. The host
//! independently maps known IDs to fixed inspections. Text grants no authority.
mod diagnostics;
mod inventory;

pub use diagnostics::{Diagnostic, Ranking};

pub use inventory::{inventory, refresh_inventory};

/// A compiled method for a task. The host independently decides which facts to read.
pub struct Skill {
    /// Stable name used by explicit guide selection and host inspection routing.
    pub id: &'static str,
    /// Brief description for the local help and completion menus.
    pub summary: &'static str,
    /// Pipe-separated words and phrases scored against normalized questions.
    pub cues: &'static str,
    /// Full procedure included only when this skill is chosen.
    pub guide: &'static str,
}

// A separate, compiled procedure for each task. Names and short summaries
// serve completion. Only the selected procedure enters a model request.
macro_rules! catalog {
    ($($id:literal, $summary:literal, $cues:literal;)+) => {
        /// Catalog in display order. Equal routing scores require clarification.
        pub const ALL: &[Skill] = &[$(Skill {
            id: $id,
            summary: $summary,
            cues: $cues,
            guide: include_str!(concat!("skills/guides/", $id, ".md")),
        }),+];
    };
}

catalog! {
    "audio", "Sound devices, routing and interruptions",
        "audio|sound|alsa|pipewire|sound card|microphone|speaker";
    "bluetooth", "Controllers, radio blocks and Bluetooth service",
        "bluetooth|bluez|btusb|bluetoothctl|bluetooth adapter";
    "boot", "Current boot errors, warnings and repeated events",
        "warnings|warning|journal|journalctl|kernel errors|boot errors|system log|system logs|computer logs|errors in my system|errors on my system|system errors|boot messages|boot log|boot logs";
    "boot_time", "Boot duration and systemd startup phases",
        "time to boot|boot time|boot duration|take to boot|startup time|boot take|boot times";
    "cleanup", "Disk usage review and cleanup planning",
        "disk cleanup|clean up disk|free up space|reclaim space";
    "cpu", "Processor identity, sockets and logical CPUs",
        "processor|cpu|cores|processors|cpu model|threads per core";
    "desktop", "Desktop environment and session protocol",
        "wayland|x11|desktop environment|display server|compositor|desktop session";
    "displays", "Display connectors and graphics adapters",
        "monitors|monitor|connected displays|hdmi|display outputs|connected monitors";
    "filesystem", "Root filesystem size, available space and mounts",
        "filesystem|disk space|fstab|filesystems|free disk space";
    "firmware", "Board identity and firmware versions",
        "bios|motherboard|mainboard|dmi|uefi|firmware version|main board|bios update";
    "gamepad", "Linux game controllers and joystick interfaces",
        "game controller|game controllers|gamepad|gamepads|game pad|joystick|joysticks|xbox controller|playstation controller";
    "governor", "CPU frequency policy and scaling driver",
        "cpu governor|frequency scaling|cpufreq|scaling driver|governors";
    "graphics", "Graphics adapters, VRAM and current activity",
        "gpu|gpus|graphics|vram|rendering|video card|video cards|graphics cards|graphics card|gpu usage|gpu utilization";
    "hardware", "Processor, physical RAM and graphics inventory",
        "hardware inventory|processor and installed memory";
    "inference", "Model residency, processor placement and memory",
        "ollama|inference|llm|llms|language model|language models|models loaded|loaded models|model loaded|model residency|model placement";
    "kernel", "Kernel release, modules and driver changes",
        "loaded modules|kernel modules|kernel drivers|kernel module|running kernel|what kernel|which kernel|kernel release";
    "layout", "Block devices, partitions and mount points",
        "mounts|mount points|partition layout|partitions|disk layout|mountpoints|partition table";
    "memory", "DIMMs, kernel memory and swap",
        "ram|dimm|dimms|memory speed|installed memory|physical memory|swap|memory modules|memory sticks|installed ram|ddr5|ddr4|memtotal|memavailable|available memory|available ram|what memory|how much memory|my memory|memory in this computer|list memory";
    "network", "Network adapters, PCI identity and driver binding",
        "wifi|wi fi|wireless|network card|network adapter|network interfaces|network hardware|network controller|nic|ethernet|connectivity|wifi adapter|wi fi adapter|network cards|wireless adapter|wireless card";
    "packages", "Installed package totals and dependency reasons",
        "packages|package stats|package count|installed software|pacman|dpkg|rpm|installed package|package manager|package inventory";
    "power", "Power supplies and battery diagnostics",
        "battery|power supply|ac adapter|battery health";
    "processes", "Top processes by CPU or resident memory",
        "processes|top memory|rss|memory hogs|top processes|cpu processes|memory processes|top cpu|cpu hogs|processes using|processes are using|processes by cpu|using the most cpu|using the most memory|most cpu|most memory|highest cpu|highest memory|running processes|most ram|cpu usage by process";
    "project", "Project folders, staged files and verification",
        "project directory|project folder|directory for a project|folder for a project|create a project|text files";
    "python", "Project-local Python environments and scripts",
        "python|virtual environment|venv|virtualenv|project venv";
    "servers", "Local inference processes and visible listeners",
        "inference server|inference servers|model servers|model server|ollama servers|ollama server|llm servers|llm server";
    "services", "Service enablement and runtime state",
        "services|service|systemd units|enabled at boot|systemd service|enabled services|failed services";
    "shell", "Shell startup, aliases, prompt and line editing",
        "bash|starship|prompt|completion|bashrc|shell history|atuin";
    "storage", "Physical disks, bus types and capacities",
        "storage|nvme|disks|drives|ssd|block devices|hard disk|hard disks|drive model|ssds|block device";
    "system", "Distribution, kernel and hardware overview",
        "system overview|overview of my system|overview of this system|overview of the system|system info|system information|system specs|system summary|distro|distribution|kernel version|operating system|what os|kind of system|what system am i running|which system am i running|what computer am i running|what linux am i running|system details|hardware overview|my system specs|which os|specs of my system|system hardware|computer specs";
    "thermal", "Temperatures, cooling and sensor limits",
        "temperatures|sensors|thermal|cooling|temperature|thermals|overheating|fan speed|temperature of my cpu|temperature of my gpu|temperature of the cpu|temperature of the gpu|cpu temperature|gpu temperature|cpu and gpu temperatures|temperatures of my cpu|temperatures of my gpu";
    "usb", "USB devices, hubs and incomplete enumeration",
        "usb|peripherals|usb devices|usb ports";
    "workspace", "Temporary workspaces and verified file creation",
        "temporary directory|temp dir|tempdir|temporary folder|workspace|hello weft|temporary file|temp folder|mktemp";
}

/// Canonical words shared by guide routing, reference detection and local
/// answers. The original question remains intact for the request itself.
pub fn normalize(question: &str) -> String {
    question
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Broad overview requests must end here so "my computer logs" remains a
/// journal request. The shell uses the same test to present a local answer.
pub fn overview_request(words: &str) -> bool {
    [
        "my system",
        "this system",
        "my computer",
        "this computer",
        "my machine",
        "this machine",
        "my pc",
        "this pc",
    ]
    .iter()
    .any(|name| words.ends_with(&format!("tell me about {name}")))
}

/// Match whole normalized terms. A score tie is a reason to defer inspection,
/// never an implicit choice of the first entry in catalog order.
pub fn select(question: &str) -> Option<&'static Skill> {
    let matches = candidates(question);
    (matches.len() == 1).then(|| matches[0])
}

/// Keep tied leaders for clarification. Do not infer authority to collect
/// host information from fuzzy similarity or an earlier model response.
pub fn candidates(question: &str) -> Vec<&'static Skill> {
    let words = normalize(question);
    let text = format!(" {words} ");
    let (mut best, mut high) = (Vec::new(), 0);
    for sk in ALL {
        // A bare request for "my system" is a broad overview. Never
        // let this prefix outrank a specific subject such as system logs.
        let score: usize = sk
            .cues
            .split('|')
            .filter(|cue| text.contains(&format!(" {cue} ")))
            .map(|cue| cue.split_whitespace().count())
            .sum();
        let score = if sk.id == "system" && overview_request(&words) {
            score.max(1)
        } else {
            score
        };
        if score > high {
            best.clear();
            high = score;
        }
        if high > 0 && score == high {
            best.push(sk);
        }
    }
    best
}

/// Look up an exact, case-sensitive guide identifier.
pub fn named(id: &str) -> Option<&'static Skill> {
    ALL.iter().find(|s| s.id == id)
}

#[test]
fn whole_terms_and_ambiguity() {
    for (q, id) in [
        ("Basic stats about the packages in my system?", "packages"),
        ("What is my Wi-Fi card?", "network"),
        ("How much RAM?", "memory"),
        ("What are the 5 processes using the most cpu?", "processes"),
        ("What processes are using the most CPU?", "processes"),
        ("Top 5 CPU processes", "processes"),
        ("Show processes using the most memory", "processes"),
        ("What is my SYSTEM informATION?", "system"),
        ("Tell me about my system.", "system"),
        ("Tell me about my computer", "system"),
        ("Tell me about my computer logs", "boot"),
        ("My computer specs", "system"),
        ("Tell me about my system logs.", "boot"),
        ("Which OS am I running?", "system"),
        ("Tell me about the RAM in this computer", "memory"),
        ("any warnings?", "boot"),
        ("Can you give me an overview of my system?", "system"),
        ("what distro am I running?", "system"),
        (
            "Have there been any errors or warnings in my system logs?",
            "boot",
        ),
    ] {
        assert_eq!(select(q).unwrap().id, id)
    }
    assert!(select("program").is_none());
    assert!(select("RAM and CPU").is_none());
}

/// Short fuzzy suggestions for human discovery. This path is deliberately
/// separate from routing. A likely spelling match must not initiate a probe.
pub fn suggest(input: &str) -> Vec<&'static Skill> {
    if input.is_empty() || input.len() > 64 {
        return Vec::new();
    }
    let mut ranked = Vec::new();
    for skill in ALL {
        let score = std::iter::once(skill.id)
            .chain(skill.cues.split('|'))
            .filter_map(|cue| bd_search::fuzzy_match(input, cue).map(|hit| hit.cost))
            .min();
        if let Some(cost) = score {
            ranked.push((cost, skill));
        }
    }
    ranked.sort_by_key(|(cost, skill)| (*cost, skill.id));
    ranked.into_iter().take(6).map(|(_, s)| s).collect()
}

#[test]
fn discovery_does_not_grant_inspection() {
    assert_eq!(suggest("bltth").first().unwrap().id, "bluetooth");
    assert_eq!(suggest("nvm").first().unwrap().id, "storage");
    assert!(select("bltth").is_none());
    assert!(suggest("").is_empty());
    for skill in ALL {
        assert_eq!(ALL.iter().filter(|s| s.id == skill.id).count(), 1);
        assert!(!skill.cues.is_empty() && !skill.guide.is_empty());
    }
}

#[test]
fn natural_requests_and_boundaries() {
    for (question, id) in [
        ("What kind of system am I running?", "system"),
        ("What kind of wifi card do I have?", "network"),
        ("How many errors are in my system logs?", "boot"),
        ("Any errors in my system?", "boot"),
        ("What errors are in my system logs?", "boot"),
        ("What RAM is in my computer?", "memory"),
        ("What GPU's are in this computer?", "graphics"),
        ("Are any language models loaded?", "inference"),
        (
            "Make a directory for a project in my home directory. Add 3 text files.",
            "project",
        ),
        ("Use Python to create a virtual environment", "python"),
        (
            "Create a temporary directory and write Hello Weft into a file",
            "workspace",
        ),
    ] {
        assert_eq!(select(question).map(|s| s.id), Some(id), "{question}");
    }
    for question in [
        "RAM and CPU",
        "count compilation errors",
        "my website logs",
        "boot loader",
        "a video game",
        "server room",
        "layout a document",
        "the error in my program",
    ] {
        assert!(select(question).is_none(), "{question}");
    }
    for skill in ALL {
        assert!(
            skill.summary.len() <= 72 && !skill.summary.is_empty(),
            "{}",
            skill.id
        );
        assert!(skill.guide.len() <= 512, "{}", skill.id);
        assert!(
            !skill.guide.trim().chars().any(char::is_control),
            "{}",
            skill.id
        );
    }
}
