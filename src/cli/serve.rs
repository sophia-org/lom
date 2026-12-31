//! Protected production entry point; protocol ownership lives in `service`.

use crate::{
    config::{ModuleKind, PanelConfig, Renderer, parse_shell_config},
    render::{GpuGrant, RendererWorker},
    runtime::validate_theme,
    service::{ContentRenderer, ShellService},
};
use sophia_shell_client::ShellClientOptions;
use sophia_shell_protocol::{
    SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT, SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE,
    SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER, SOPHIA_SHELL_CAPABILITY_INDICATOR_ACTIVATION,
    SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS,
};
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::atomic::AtomicBool;
use std::{path::Path, time::Duration};

/// The binary that entered `--serve`; never inferred from argv[0] or the
/// environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    /// `lom --serve`: GPU or the production CPU direct fill.
    Ordinary,
    #[cfg(feature = "experimental-panel-transfer")]
    PanelTrial,
    #[cfg(feature = "experimental-panel-pull")]
    Pull,
    /// Explicit default-off SFT; CPU owned-ring only, same scene and service.
    #[cfg(feature = "experimental-frame-transactions")]
    FrameTransactions,
    #[cfg(feature = "experimental-frame-transactions")]
    LeanFrames,
    /// `lom-cpu-reference --serve`: only the Vello CPU direct and copy arms.
    #[cfg(feature = "diagnostic-cpu-reference")]
    CpuReference,
    /// `lom-cpu-cadence --serve`: the same arms, redirtied to a fixed quota.
    #[cfg(feature = "diagnostic-cpu-reference")]
    CpuCadence,
    /// Fixed cadence using ordinary CPU direct fill without diagnostic hashing.
    #[cfg(feature = "diagnostic-cpu-reference")]
    CpuCadenceNoChecksum,
    #[cfg(feature = "diagnostic-cpu-reference")]
    CpuRegions,
    #[cfg(feature = "diagnostic-cpu-reference")]
    CpuRegionsFull,
    #[cfg(feature = "diagnostic-cpu-reference")]
    CpuRegionCadence,
    #[cfg(feature = "diagnostic-cpu-reference")]
    CpuRegionCadenceFull,
}

#[cfg(feature = "diagnostic-cpu-reference")]
pub(super) const REFUSE_GPU: &str = "lom-cpu-reference refuses the GPU renderer";
#[cfg(feature = "diagnostic-cpu-reference")]
pub(super) const REFUSE_GPU_CADENCE: &str = "lom-cpu-cadence refuses the GPU renderer";

impl Entry {
    fn revision(self) -> u16 {
        #[cfg(feature = "experimental-panel-pull")]
        if self == Self::Pull {
            return 19;
        }
        #[cfg(feature = "experimental-frame-transactions")]
        if matches!(self, Self::FrameTransactions | Self::LeanFrames) {
            return 13;
        }
        10
    }

    #[cfg(feature = "diagnostic-cpu-reference")]
    fn region_sequence(self) -> Option<bool> {
        match self {
            Self::CpuRegions => Some(false),
            Self::CpuRegionsFull => Some(true),
            _ => None,
        }
    }

    #[cfg(feature = "diagnostic-cpu-reference")]
    fn region_cadence(self) -> Option<bool> {
        match self {
            Self::CpuRegionCadence => Some(false),
            Self::CpuRegionCadenceFull => Some(true),
            _ => None,
        }
    }

    fn admit(self, renderer: Renderer) -> Result<(), String> {
        let (allowed, refusal): (&[Renderer], &str) = match self {
            #[cfg(feature = "experimental-panel-transfer")]
            Entry::PanelTrial => (
                &[Renderer::Cpu],
                "the private transfer requires the full Vello CPU renderer",
            ),
            #[cfg(feature = "experimental-panel-pull")]
            Entry::Pull => (&[Renderer::Cpu], "pull requires CPU"),
            Entry::Ordinary => (
                &[Renderer::Gpu, Renderer::Cpu],
                "the cpu-copy-reference renderer requires lom-cpu-reference",
            ),
            #[cfg(feature = "experimental-frame-transactions")]
            Entry::FrameTransactions | Entry::LeanFrames => (
                &[Renderer::Gpu, Renderer::Cpu],
                "SFT requires an ordinary renderer",
            ),
            #[cfg(feature = "diagnostic-cpu-reference")]
            Entry::CpuReference => (&[Renderer::Cpu, Renderer::CpuCopyReference], REFUSE_GPU),
            #[cfg(feature = "diagnostic-cpu-reference")]
            Entry::CpuCadence => (
                &[Renderer::Cpu, Renderer::CpuCopyReference],
                REFUSE_GPU_CADENCE,
            ),
            #[cfg(feature = "diagnostic-cpu-reference")]
            Entry::CpuCadenceNoChecksum => (
                &[Renderer::Cpu],
                "lom-cpu-cadence-no-checksum requires the cpu renderer",
            ),
            #[cfg(feature = "diagnostic-cpu-reference")]
            Entry::CpuRegions
            | Entry::CpuRegionsFull
            | Entry::CpuRegionCadence
            | Entry::CpuRegionCadenceFull => (
                &[Renderer::Cpu],
                "region sequence requires the cpu renderer",
            ),
        };
        if allowed.contains(&renderer) {
            Ok(())
        } else {
            Err(refusal.into())
        }
    }
}

pub(super) fn run(
    entry: Entry,
    dma: Option<bool>,
    renderer: Option<Renderer>,
) -> Result<(), String> {
    run_with_renderer(entry, dma, renderer, |epoch, dma, renderer, stop| {
        start_renderer(entry, epoch, dma, renderer, &stop.flag, stop.wake.as_fd())
    })
}

/// Start the resolved renderer. CPU reads no GPU grant and never falls back to
/// GPU; its record states the source-selected renderer, not admission: an
/// inherited grant may exist but is not used.
fn start_renderer(
    entry: Entry,
    epoch: u64,
    dma: bool,
    renderer: Renderer,
    stop: &AtomicBool,
    wake: BorrowedFd<'_>,
) -> Result<RendererWorker, String> {
    #[cfg(feature = "diagnostic-cpu-reference")]
    if let Some(full) = entry.region_sequence().or(entry.region_cadence()) {
        entry.admit(renderer)?;
        let diagnostic = if entry.region_cadence().is_some() {
            "cpu-region-cadence"
        } else {
            "cpu-region-sequence"
        };
        let worker = RendererWorker::start_cpu_until_stopped(stop, wake, false)?;
        println!(
            "lom_renderer schema=1 renderer=vello-cpu source=owned-ring-fill gpu=not-used diagnostic={diagnostic} role={}",
            if full { "full" } else { "regions" }
        );
        return Ok(worker);
    }
    #[cfg(feature = "diagnostic-cpu-reference")]
    if entry == Entry::CpuCadenceNoChecksum {
        entry.admit(renderer)?;
        let worker = RendererWorker::start_cpu_until_stopped(stop, wake, false)?;
        println!("{}", super::cpu_reference::record(renderer)?);
        println!("lom_checksum_policy schema=1 checksum=unavailable diagnostic=cpu-cadence");
        return Ok(worker);
    }
    #[cfg(feature = "diagnostic-cpu-reference")]
    if matches!(entry, Entry::CpuReference | Entry::CpuCadence) {
        entry.admit(renderer)?;
        return super::cpu_reference::start(renderer, stop, wake);
    }
    entry.admit(renderer)?;
    #[cfg(feature = "experimental-panel-transfer")]
    if entry == Entry::PanelTrial {
        if dma || renderer != Renderer::Cpu {
            return Err("incompatible private panel renderer".into());
        }
        return RendererWorker::start_cpu_copy_reference_until_stopped(stop, wake);
    }
    if renderer == Renderer::Cpu {
        let worker = RendererWorker::start_cpu_until_stopped(stop, wake, false)?;
        #[cfg(feature = "experimental-panel-pull")]
        let worker = if entry == Entry::Pull {
            worker.full_frames()
        } else {
            worker
        };
        let source = if entry.revision() == 19 {
            "pixel-pull-v1"
        } else {
            "owned-ring-fill"
        };
        println!("lom_renderer schema=1 renderer=vello-cpu source={source} gpu=not-used");
        return Ok(worker);
    }
    let grant = GpuGrant::from_environment(epoch)?;
    let trace = std::env::var_os("SOPHIA_SHELL_WORK_STATS").is_some_and(|v| v == "1");
    let started = std::time::Instant::now();
    let (worker, admission) =
        RendererWorker::start_until_stopped(grant, dma, stop, wake, move |stage| {
            if trace {
                println!(
                    "lom_gpu_startup schema=1 stage={stage} elapsed_us={}",
                    started.elapsed().as_micros()
                );
            }
        })?;
    println!("{}", admission.record("lom")?);
    Ok(worker)
}

/// An explicit argument overrides the protected panel's setting. CPU never
/// pairs with DMA-BUF, so that combination fails instead of falling back. The
/// entry's renderer refusal is also decided here, before any connection.
fn resolve(
    entry: Entry,
    dma: Option<bool>,
    renderer: Option<Renderer>,
    config: &PanelConfig,
) -> Result<(bool, Renderer), String> {
    let dma = dma.unwrap_or(config.dma_buf);
    let renderer = renderer.unwrap_or(config.renderer);
    if renderer != Renderer::Gpu && dma {
        return Err("the CPU renderer requires the owned-ring image source, not dma-buf".into());
    }
    #[cfg(feature = "experimental-frame-transactions")]
    if entry.revision() == 13 && dma {
        return Err("SFT requires the owned-ring image source".into());
    }
    entry.admit(renderer)?;
    Ok((dma, renderer))
}

fn run_with_renderer<R: ContentRenderer>(
    entry: Entry,
    dma: Option<bool>,
    renderer: Option<Renderer>,
    start: impl FnOnce(u64, bool, Renderer, &super::shutdown::Shutdown) -> Result<R, String>,
) -> Result<(), String> {
    #[cfg(feature = "experimental-panel-pull")]
    let source = if entry == Entry::Pull {
        Some(super::authentication::panel_source()?)
    } else {
        None
    };
    let stop = super::shutdown::Shutdown::install()?;
    let result = serve(
        &stop,
        entry,
        dma,
        renderer,
        #[cfg(feature = "experimental-panel-pull")]
        source,
        start,
    );
    if stop.requested() {
        // Dropping the connection revokes this owner's content and leaves any
        // ambiguous submission with its original owner; nothing is replayed.
        println!("lom_shell_shutdown schema=1 reason=signal");
        Ok(())
    } else {
        result
    }
}

/// Read and validate the supervisor's role path and configuration.
pub fn settings() -> Result<(std::ffi::OsString, PanelConfig, crate::config::Theme), String> {
    if std::env::var_os("SOPHIA_SHELL_SOCKET").is_some() {
        return Err("SOPHIA_SHELL_SOCKET is unsupported; use SOPHIA_SHELL_9P_SOCKET".into());
    }
    let socket = std::env::var_os("SOPHIA_SHELL_9P_SOCKET")
        .filter(|path| !path.is_empty())
        .ok_or("SOPHIA_SHELL_9P_SOCKET is required for --serve")?;
    let config_path = std::env::var_os("SOPHIA_SHELL_CONFIG")
        .ok_or("SOPHIA_SHELL_CONFIG is required for --serve")?;
    let source = super::read(Path::new(&config_path))?;
    #[cfg(feature = "experimental-panel-pull")]
    crate::hover_trial::configure(&source)?;
    let (config, theme) = parse_shell_config(&source)
        .map_err(|error| format!("{}:{error}", Path::new(&config_path).display()))?;
    validate_theme(&config, &theme)?;
    Ok((socket, config, theme))
}

/// Read the supervisor's positive physical panel allowance.
pub fn allowance() -> Result<u32, String> {
    let allowance = std::env::var("SOPHIA_SHELL_BAR_THICKNESS")
        .map_err(|_| "SOPHIA_SHELL_BAR_THICKNESS is required for --serve")?
        .parse::<u32>()
        .map_err(|_| "SOPHIA_SHELL_BAR_THICKNESS must be an integer")?;
    if allowance == 0 {
        return Err("admitted shell allowance must be positive".into());
    }
    Ok(allowance)
}

fn serve<R: ContentRenderer>(
    stop: &super::shutdown::Shutdown,
    entry: Entry,
    dma: Option<bool>,
    renderer: Option<Renderer>,
    #[cfg(feature = "experimental-panel-pull")] panel_source: Option<
        sophia_image_producer::ExclusivePanel,
    >,
    start: impl FnOnce(u64, bool, Renderer, &super::shutdown::Shutdown) -> Result<R, String>,
) -> Result<(), String> {
    let (socket, config, theme) = settings()?;
    let (dma, renderer) = resolve(entry, dma, renderer, &config)?;
    #[cfg(feature = "diagnostic-cpu-reference")]
    if entry.region_sequence().is_some() || entry.region_cadence().is_some() {
        crate::service::sequence::validate_config(&config)?;
        if std::env::var_os("SOPHIA_SHELL_WORK_STATS").is_some() {
            return Err("region sequence refuses SOPHIA_SHELL_WORK_STATS".into());
        }
    }
    // The cadence owns the work counters from zero; its samples replace them.
    #[cfg(feature = "diagnostic-cpu-reference")]
    if matches!(entry, Entry::CpuCadence | Entry::CpuCadenceNoChecksum)
        && std::env::var_os("SOPHIA_SHELL_WORK_STATS").is_some()
    {
        return Err(match entry {
            Entry::CpuCadenceNoChecksum => {
                "lom-cpu-cadence-no-checksum refuses SOPHIA_SHELL_WORK_STATS"
            }
            _ => "lom-cpu-cadence refuses SOPHIA_SHELL_WORK_STATS",
        }
        .into());
    }
    let allowance = allowance()?;
    let revision = entry.revision();
    let capabilities = SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
        | SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
        | SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT
        | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
        | SOPHIA_SHELL_CAPABILITY_INDICATOR_ACTIVATION
        | sophia_shell_client::IMAGE_CAPABILITY_OWNED_RING
        | if revision == 13 {
            sophia_shell_protocol::shell_files::SHELL_FRAME_CAPABILITY
        } else {
            0
        }
        | if dma {
            sophia_shell_client::IMAGE_CAPABILITY_DMA_BUF
        } else {
            0
        };
    #[cfg(feature = "experimental-frame-transactions")]
    let capabilities = if entry == Entry::LeanFrames {
        use sophia_shell_protocol::shell_files::{
            SHELL_FRAME_LEAN_CAPABILITY, SHELL_FRAME_TERMINAL_ONLY_CAPABILITY,
        };
        capabilities | SHELL_FRAME_TERMINAL_ONLY_CAPABILITY | SHELL_FRAME_LEAN_CAPABILITY
    } else {
        capabilities
    };
    // Ordinary owned ring uses r10; only the explicit SFT entry requests r13. No
    // sealed or byte fallback. The image endpoint directory is the parent of the
    // exact role socket path.
    let endpoint_dir = Path::new(&socket)
        .parent()
        .map(|parent| parent.to_path_buf())
        .ok_or("shell socket path has no parent directory")?;
    #[cfg(feature = "experimental-panel-pull")]
    let capabilities = if entry == Entry::Pull {
        // Bar and popout surfaces, exactly. An older Session refuses this login.
        0x3004_0781
    } else {
        capabilities
    };
    let options = ShellClientOptions {
        minimum_revision: revision,
        maximum_revision: revision,
        required_capabilities: capabilities,
        handshake_timeout: Duration::from_secs(5),
    };
    #[cfg(feature = "experimental-panel-transfer")]
    let options = if entry == Entry::PanelTrial {
        if std::env::var_os("SOPHIA_LAUNCH_AUTH_FD").is_none() {
            return Err("private panel requires a launch channel".into());
        }
        sophia_shell_client::panel_trial::options(options.handshake_timeout)
    } else {
        options
    };
    stop.check()?;
    // The launch channel stays open for as long as the panel runs.
    let (connection, mut generation_channel) =
        super::authentication::connect(socket, options, || stop.requested())
            .map_err(|error| format!("shell negotiation failed: {error}"))?;
    stop.check()?;
    println!(
        "lom_shell_transport schema=1 wire=9p2000.L revision={} epoch={}",
        connection.welcome().selected_revision,
        connection.connection_epoch()
    );
    let renderer = start(connection.connection_epoch(), dma, renderer, stop)?;
    stop.check()?;
    // Holding a reader connection makes the provider sample, so only a panel
    // that shows the figures opens one.
    let services = std::env::var_os("SOPHIA_SERVICE_9P_SOCKET").filter(|_| {
        config.modules.iter().any(|module| {
            matches!(
                module.kind,
                ModuleKind::SysInfo
                    | ModuleKind::Battery
                    | ModuleKind::Volume
                    | ModuleKind::Network
                    | ModuleKind::ControlCenter
            )
        })
    });
    let mut service = ShellService::new_until_stopped(
        connection,
        config,
        theme,
        allowance,
        renderer,
        (
            stop.flag.clone(),
            Some(stop.wake.try_clone().map_err(|error| error.to_string())?),
        ),
        endpoint_dir,
    )?;
    #[cfg(feature = "experimental-panel-pull")]
    if let Some(source) = panel_source {
        service.bind_pull(source)?;
    }
    if let Some(path) = services {
        match super::authentication::system_reader(path, &mut generation_channel, || {
            stop.requested()
        }) {
            Ok(reader) => service.attach_system(reader),
            Err(error) => eprintln!("lom_system schema=1 status=unavailable reason={error:?}"),
        }
    }
    drive(entry, &mut service, |_| stop.requested())
}

/// The owner loop. The reporter comes first: it disables counters when unset,
/// which the cadence must then find disabled and enable from zero.
fn drive<R: ContentRenderer>(
    entry: Entry,
    service: &mut ShellService<R>,
    stop: impl Fn(&ShellService<R>) -> bool,
) -> Result<(), String> {
    let mut reporter = super::work_statistics::Reporter::new(service);
    #[cfg(not(feature = "diagnostic-cpu-reference"))]
    let _ = entry;
    #[cfg(feature = "diagnostic-cpu-reference")]
    if matches!(entry, Entry::CpuCadence | Entry::CpuCadenceNoChecksum) {
        service.enable_diagnostic_cadence()?;
        println!("{}", super::cpu_reference::cadence_record());
    }
    #[cfg(feature = "diagnostic-cpu-reference")]
    if let Some(full) = entry.region_sequence() {
        service.enable_region_sequence(full)?;
    }
    #[cfg(feature = "diagnostic-cpu-reference")]
    if let Some(full) = entry.region_cadence() {
        service.enable_region_cadence(full)?;
        println!(
            "lom_cadence schema=1 mode=alternate-after-presented quota={} diagnostic=cpu-region-cadence",
            crate::service::CADENCE_QUOTA
        );
    }
    let result = (|| {
        while !stop(service) {
            let presented = service.step()?;
            reporter.emit(service, false)?;
            if presented == 0 {
                service.wait_for_work_until(reporter.deadline())?;
            }
        }
        Ok(())
    })();
    reporter.emit(service, true)?;
    #[cfg(feature = "diagnostic-cpu-reference")]
    if let Some(record) = service.cadence_final() {
        println!("{record}");
    }
    #[cfg(feature = "diagnostic-cpu-reference")]
    if let Some(record) = service.region_sequence_final() {
        println!("{record}");
    }
    result
}

/// The production owner loop for the service cadence tests, which own the
/// socket peer; `Some` selects cadence with the requested checksum policy.
#[cfg(all(test, feature = "diagnostic-cpu-reference", target_os = "linux"))]
pub(crate) fn drive_for_tests<R: ContentRenderer>(
    cadence: Option<bool>,
    service: &mut ShellService<R>,
    stop: impl Fn(&ShellService<R>) -> bool,
) -> Result<(), String> {
    let entry = match cadence {
        Some(true) => Entry::CpuCadence,
        Some(false) => Entry::CpuCadenceNoChecksum,
        None => Entry::CpuReference,
    };
    drive(entry, service, stop)
}

// Needs the pixel connection, which only Linux has so far.
#[cfg(all(test, target_os = "linux"))]
#[path = "../../tests/support/shutdown.rs"]
mod tests;
