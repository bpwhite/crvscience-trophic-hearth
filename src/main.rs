// Copyright (C) 2026 CRV Science Network (https://crvscience.com)
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://gnu.org>.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(unsafe_code)]

use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use trophic_hearth::app::{render_headless_screenshot, TrophicHearthApp};
use trophic_hearth::audio::export_ambient_soundscape_wav;
use trophic_hearth::cascade_sweep::export_cascade_sweep_files;
use trophic_hearth::ena::{
    export_ena_audit_files, format_ena_audit_csv, format_ena_audit_table, run_ena_audit,
};
use trophic_hearth::enrichment::{
    export_enrichment_sweep_files, format_enrichment_sweep_csv, format_enrichment_sweep_table,
    run_enrichment_bifurcation_sweep,
};
use trophic_hearth::icon::app_egui_icon;
use trophic_hearth::persistence::TrophicSnapshotV1;
use trophic_hearth::stability::{
    export_stability_audit_files, format_stability_audit_csv, format_stability_audit_table,
    run_trophic_stability_audit,
};
use trophic_hearth::trophic::{BiomeKind, TrophicFocus, TrophicStratum};
use trophic_hearth::world::RainforestWorld;

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum CliBiome {
    Tidepool,
    Brine,
    Rift,
    Pnw,
    Vent,
    Lake,
    Coral,
    Kelp,
    Rainforest,
}

impl From<CliBiome> for BiomeKind {
    fn from(v: CliBiome) -> Self {
        match v {
            CliBiome::Tidepool => BiomeKind::RockyIntertidalTidepool,
            CliBiome::Brine => BiomeKind::ColdSeepBrinePool,
            CliBiome::Rift => BiomeKind::MidwaterPelagicRift,
            CliBiome::Pnw => BiomeKind::PnwOldGrowthSalmonCreek,
            CliBiome::Vent => BiomeKind::DeepSeaHydrothermalVent,
            CliBiome::Lake => BiomeKind::TemperateFreshwaterLake,
            CliBiome::Coral => BiomeKind::IndoPacificCoralReef,
            CliBiome::Kelp => BiomeKind::PacificKelpForest,
            CliBiome::Rainforest => BiomeKind::NeotropicalRainforest,
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "trophic-hearth",
    version = "0.9.3",
    about = "Nine-Biome 3D Living Trophic Diorama, Fireplace, and Bioacoustic Ecosystem Simulator"
)]
struct Cli {
    /// Initial biome (tidepool, brine, rift, pnw, vent, lake, coral, kelp, rainforest)
    #[arg(long, value_enum, default_value_t = CliBiome::Tidepool)]
    biome: CliBiome,

    /// Optional trophic stratum focus index (0=Decomposers .. 4=Tertiary Carnivores)
    #[arg(long)]
    stratum: Option<usize>,

    /// Launch directly into borderless-HUD Zen Hearth Mode
    #[arg(long, default_value_t = false)]
    hearth_mode: bool,

    /// SQLite WAL persistence database path
    #[arg(long, default_value = "trophic_hearth.sqlite3")]
    db: PathBuf,

    /// Deterministic world RNG seed
    #[arg(long, default_value_t = 2026_1116)]
    seed: u64,

    /// Render an offscreen 1600x1000 RGBA PNG screenshot without opening a GUI window
    #[arg(long)]
    headless_screenshot: Option<PathBuf>,

    /// Select preset view (1=Tidepool, 2=Coral Reef, 3=Hydrothermal Vent) for --headless-screenshot
    #[arg(long, default_value_t = 1)]
    screenshot_view: u8,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Launch the interactive 3D Living Diorama Fireplace GUI (default)
    Gui {
        /// Initial biome (tidepool, brine, rift, pnw, vent, lake, coral, kelp, rainforest)
        #[arg(long, value_enum, default_value_t = CliBiome::Tidepool)]
        biome: CliBiome,

        /// Optional trophic stratum focus index (0=Decomposers .. 4=Tertiary Carnivores)
        #[arg(long)]
        stratum: Option<usize>,

        /// Launch directly into borderless-HUD Zen Hearth Mode
        #[arg(long, default_value_t = false)]
        hearth_mode: bool,

        /// SQLite WAL persistence database path
        #[arg(long, default_value = "trophic_hearth.sqlite3")]
        db: PathBuf,

        /// Deterministic world RNG seed
        #[arg(long, default_value_t = 2026_1116)]
        seed: u64,
    },

    /// Run a headless diurnal ecological simulation and write JSON telemetry
    Simulate {
        /// Biome to simulate (tidepool, brine, rift, pnw, vent, lake, coral, kelp, rainforest)
        #[arg(long, value_enum, default_value_t = CliBiome::Tidepool)]
        biome: CliBiome,

        /// Simulated ecological hours to run
        #[arg(long, default_value_t = 24.0)]
        hours: f32,

        /// Physics integration time step in real-equivalent seconds
        #[arg(long, default_value_t = 0.05)]
        dt: f32,

        /// Output JSON snapshot path
        #[arg(long, default_value = "trophic_simulation_report.json")]
        output: PathBuf,

        /// Deterministic world RNG seed
        #[arg(long, default_value_t = 2026_1116)]
        seed: u64,
    },

    /// Synthesize a stereo procedural bioacoustic soundscape WAV file
    ExportWav {
        /// Duration in seconds
        #[arg(long, default_value_t = 18.0)]
        seconds: f32,

        /// Output WAV path
        #[arg(long, default_value = "trophic_hearth.wav")]
        output: PathBuf,
    },

    /// Run trophic cascade resilience & keystone perturbation sensitivity sweep (JSON + CSV)
    CascadeSweep {
        /// Biome to sweep (omit for all 9 biomes)
        #[arg(long, value_enum)]
        biome: Option<CliBiome>,

        /// Simulated ODE duration in seconds
        #[arg(long, default_value_t = 12.0)]
        seconds: f32,

        /// ODE integration step in seconds
        #[arg(long, default_value_t = 0.05)]
        dt: f32,

        /// Output folder for trophic_cascade_sweep.json and .csv
        #[arg(long, default_value = "exports")]
        out_dir: PathBuf,
    },

    /// Compute 6x6 ODE Jacobian eigenvalues, May complexity & Neubert-Caswell reactivity audit
    StabilityAudit {
        /// Biome to audit (omit for all 9 biomes)
        #[arg(long, value_enum)]
        biome: Option<CliBiome>,

        /// Output format (table, json, csv, or files)
        #[arg(long, default_value = "table")]
        format: String,

        /// Output file path (for json/csv) or directory (for --format files)
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// Run Paradox of Enrichment (0.6x..2.8x GPP) & Q10 thermal warming bifurcation sweep
    EnrichmentSweep {
        /// Biome to sweep (omit for all 9 biomes)
        #[arg(long, value_enum)]
        biome: Option<CliBiome>,

        /// Temperature warming offset in degrees Celsius (Q10_prod=1.4 vs Q10_cons=2.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        delta_temp_c: f32,

        /// Simulated ODE duration in seconds
        #[arg(long, default_value_t = 24.0)]
        seconds: f32,

        /// ODE integration step in seconds
        #[arg(long, default_value_t = 0.05)]
        dt: f32,

        /// Output format (table, json, csv, or files)
        #[arg(long, default_value = "table")]
        format: String,

        /// Output file path (for json/csv) or directory (for --format files)
        #[arg(long)]
        out: Option<PathBuf>,
    },

    /// Compute Ulanowicz Ecological Network Analysis (Ascendency, Overhead, Robustness) & Finn Cycling Index (FCI)
    EnaAudit {
        /// Biome to audit (omit for all 9 biomes)
        #[arg(long, value_enum)]
        biome: Option<CliBiome>,

        /// Output format (table, json, csv, or files)
        #[arg(long, default_value = "table")]
        format: String,

        /// Output file path (for json/csv) or directory (for --format files)
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn attach_parent_console_if_cli_args() {
    if std::env::args_os().len() > 1 {
        unsafe {
            let _ = windows_sys::Win32::System::Console::AttachConsole(u32::MAX);
        }
    }
}

fn validate_stratum(idx: usize) -> Result<TrophicStratum, String> {
    if idx > 4 {
        return Err(format!("Invalid --stratum {idx} (expected 0..=4)"));
    }
    TrophicStratum::from_index(idx)
        .ok_or_else(|| format!("Invalid --stratum {idx} (expected 0..=4)"))
}

fn launch_gui(
    biome: CliBiome,
    stratum: Option<usize>,
    hearth_mode: bool,
    db: PathBuf,
    seed: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let initial_stratum = stratum.map(validate_stratum).transpose()?;
    let mut world = RainforestWorld::new_for_biome(biome.into(), seed);
    if let Some(st) = initial_stratum {
        world.focus = TrophicFocus::Single(st);
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([920.0, 580.0])
            .with_icon(app_egui_icon())
            .with_title("TrophicHearth v0.9.3 - Nine-Biome 3D Living Trophic Diorama"),
        ..Default::default()
    };

    eframe::run_native(
        "TrophicHearth v0.9.3",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(TrophicHearthApp::new(
                cc,
                world,
                Some(db),
                hearth_mode,
            )))
        }),
    )
    .map_err(|e| format!("eframe error: {e}"))?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    attach_parent_console_if_cli_args();

    let cli = Cli::parse();

    if let Some(out_path) = cli.headless_screenshot {
        render_headless_screenshot(&out_path, cli.screenshot_view)?;
        return Ok(());
    }

    match cli.command {
        None => launch_gui(cli.biome, cli.stratum, cli.hearth_mode, cli.db, cli.seed)?,
        Some(Commands::Gui {
            biome,
            stratum,
            hearth_mode,
            db,
            seed,
        }) => launch_gui(biome, stratum, hearth_mode, db, seed)?,

        Some(Commands::Simulate {
            biome,
            hours,
            dt,
            output,
            seed,
        }) => {
            let mut world = RainforestWorld::new_for_biome(biome.into(), seed);
            world.diurnal.minutes_per_real_sec = 10.0;
            let total_real_sec = (hours * 60.0) / world.diurnal.minutes_per_real_sec;
            let steps = (total_real_sec / dt).ceil() as usize;

            for _ in 0..steps {
                world.step(dt);
                world.pending_sounds.clear();
            }

            let snap = TrophicSnapshotV1::from_world("headless_run", world);
            let json = serde_json::to_string_pretty(&snap)?;
            std::fs::write(&output, json)?;
            println!(
                "Completed {:.1}h {:?} trophic simulation ({} steps) -> {}",
                hours,
                biome,
                steps,
                output.display()
            );
        }

        Some(Commands::ExportWav { seconds, output }) => {
            export_ambient_soundscape_wav(&output, seconds)?;
            println!(
                "Synthesized {:.1}s stereo bioacoustic WAV -> {}",
                seconds,
                output.display()
            );
        }

        Some(Commands::CascadeSweep {
            biome,
            seconds,
            dt,
            out_dir,
        }) => {
            let filter = biome.map(BiomeKind::from);
            let (jp, cp, rep) = export_cascade_sweep_files(&out_dir, filter, seconds, dt)?;
            println!(
                "Completed trophic cascade sensitivity sweep ({} biome(s), {} rows): Intact resilience {:.2} vs Keystone-Removed {:.2} (delta {:+.2})",
                rep.biome_count,
                rep.rows.len(),
                rep.mean_resilience_intact,
                rep.mean_resilience_keystone_removed,
                rep.keystone_vulnerability_delta
            );
            println!("  Wrote JSON -> {} and CSV -> {}", jp.display(), cp.display());
        }

        Some(Commands::StabilityAudit { biome, format, out }) => {
            let filter = biome.map(BiomeKind::from);
            match format.trim().to_ascii_lowercase().as_str() {
                "files" => {
                    let dir = out.unwrap_or_else(|| PathBuf::from("exports"));
                    let (jp, cp, rep) = export_stability_audit_files(&dir, filter)?;
                    println!(
                        "Completed Jacobian stability & reactivity audit ({} biome(s), {} regimes) -> {} & {}",
                        rep.biome_count,
                        rep.rows.len(),
                        jp.display(),
                        cp.display()
                    );
                }
                "json" => {
                    let rep = run_trophic_stability_audit(filter);
                    let txt = serde_json::to_string_pretty(&rep)?;
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote Jacobian stability audit JSON -> {}", p.display());
                    } else {
                        println!("{txt}");
                    }
                }
                "csv" => {
                    let rep = run_trophic_stability_audit(filter);
                    let txt = format_stability_audit_csv(&rep);
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote Jacobian stability audit CSV -> {}", p.display());
                    } else {
                        print!("{txt}");
                    }
                }
                _ => {
                    let rep = run_trophic_stability_audit(filter);
                    let txt = format_stability_audit_table(&rep);
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote Jacobian stability audit table -> {}", p.display());
                    } else {
                        print!("{txt}");
                    }
                }
            }
        }

        Some(Commands::EnrichmentSweep {
            biome,
            delta_temp_c,
            seconds,
            dt,
            format,
            out,
        }) => {
            let filter = biome.map(BiomeKind::from);
            match format.trim().to_ascii_lowercase().as_str() {
                "files" => {
                    let dir = out.unwrap_or_else(|| PathBuf::from("exports"));
                    let (jp, cp, rep) =
                        export_enrichment_sweep_files(&dir, filter, delta_temp_c, seconds, dt)?;
                    println!(
                        "Completed Paradox of Enrichment & Q10 sweep ({} biome(s), dT={:+.1}C, {} rows) -> {} & {}",
                        rep.biome_count,
                        rep.delta_temp_c,
                        rep.rows.len(),
                        jp.display(),
                        cp.display()
                    );
                }
                "json" => {
                    let rep = run_enrichment_bifurcation_sweep(filter, delta_temp_c, seconds, dt);
                    let txt = serde_json::to_string_pretty(&rep)?;
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote enrichment sweep JSON -> {}", p.display());
                    } else {
                        println!("{txt}");
                    }
                }
                "csv" => {
                    let rep = run_enrichment_bifurcation_sweep(filter, delta_temp_c, seconds, dt);
                    let txt = format_enrichment_sweep_csv(&rep);
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote enrichment sweep CSV -> {}", p.display());
                    } else {
                        print!("{txt}");
                    }
                }
                _ => {
                    let rep = run_enrichment_bifurcation_sweep(filter, delta_temp_c, seconds, dt);
                    let txt = format_enrichment_sweep_table(&rep);
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote enrichment sweep table -> {}", p.display());
                    } else {
                        print!("{txt}");
                    }
                }
            }
        }

        Some(Commands::EnaAudit { biome, format, out }) => {
            let filter = biome.map(BiomeKind::from);
            match format.trim().to_ascii_lowercase().as_str() {
                "files" => {
                    let dir = out.unwrap_or_else(|| PathBuf::from("exports"));
                    let (jp, cp, rep) = export_ena_audit_files(&dir, filter)?;
                    println!(
                        "Completed Ulanowicz ENA & Finn Cycling audit ({} biome(s), Intact A/C={:.3}, FCI={:.3}) -> {} & {}",
                        rep.biome_count,
                        rep.mean_relative_ascendency_intact,
                        rep.mean_finn_cycling_index_intact,
                        jp.display(),
                        cp.display()
                    );
                }
                "json" => {
                    let rep = run_ena_audit(filter);
                    let txt = serde_json::to_string_pretty(&rep)?;
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote ENA audit JSON -> {}", p.display());
                    } else {
                        println!("{txt}");
                    }
                }
                "csv" => {
                    let rep = run_ena_audit(filter);
                    let txt = format_ena_audit_csv(&rep);
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote ENA audit CSV -> {}", p.display());
                    } else {
                        print!("{txt}");
                    }
                }
                _ => {
                    let rep = run_ena_audit(filter);
                    let txt = format_ena_audit_table(&rep);
                    if let Some(p) = out {
                        std::fs::write(&p, &txt)?;
                        println!("Wrote ENA audit table -> {}", p.display());
                    } else {
                        print!("{txt}");
                    }
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stratum_cli_range_validation_rejects_out_of_bounds() {
        for idx in 0..=4 {
            assert!(validate_stratum(idx).is_ok(), "stratum {idx} should be valid");
        }
        let err5 = validate_stratum(5).expect_err("stratum 5 must be rejected");
        assert_eq!(err5, "Invalid --stratum 5 (expected 0..=4)");
        let err99 = validate_stratum(99).expect_err("stratum 99 must be rejected");
        assert_eq!(err99, "Invalid --stratum 99 (expected 0..=4)");

        let parsed = Cli::try_parse_from(["trophic-hearth", "--stratum", "7"]).expect("clap parses usize");
        let res = parsed.stratum.map(validate_stratum).transpose();
        assert_eq!(
            res.expect_err("stratum 7 fails validation"),
            "Invalid --stratum 7 (expected 0..=4)"
        );
    }

    #[test]
    fn cli_parses_cascade_sweep_subcommand_and_biome_filter() {
        let parsed = Cli::try_parse_from([
            "trophic-hearth",
            "cascade-sweep",
            "--biome",
            "kelp",
            "--seconds",
            "8.0",
            "--dt",
            "0.05",
            "--out-dir",
            "sweep_out",
        ])
        .expect("clap parses cascade-sweep");
        match parsed.command {
            Some(Commands::CascadeSweep {
                biome,
                seconds,
                dt,
                out_dir,
            }) => {
                assert_eq!(biome, Some(CliBiome::Kelp));
                assert!((seconds - 8.0).abs() < 1e-6);
                assert!((dt - 0.05).abs() < 1e-6);
                assert_eq!(out_dir, PathBuf::from("sweep_out"));
            }
            other => panic!("Expected CascadeSweep, got {:?}", other),
        }
    }

    #[test]
    fn cli_cascade_sweep_defaults_to_all_biomes() {
        let parsed = Cli::try_parse_from(["trophic-hearth", "cascade-sweep"])
            .expect("clap parses cascade-sweep defaults");
        match parsed.command {
            Some(Commands::CascadeSweep {
                biome,
                seconds,
                dt,
                out_dir,
            }) => {
                assert_eq!(biome, None);
                assert!((seconds - 12.0).abs() < 1e-6);
                assert!((dt - 0.05).abs() < 1e-6);
                assert_eq!(out_dir, PathBuf::from("exports"));
            }
            other => panic!("Expected CascadeSweep, got {:?}", other),
        }
    }

    #[test]
    fn cli_parses_stability_audit_subcommand() {
        let parsed = Cli::try_parse_from([
            "trophic-hearth",
            "stability-audit",
            "--biome",
            "tidepool",
            "--format",
            "json",
            "--out",
            "exports/stability.json",
        ])
        .expect("clap parses stability-audit");
        match parsed.command {
            Some(Commands::StabilityAudit { biome, format, out }) => {
                assert_eq!(biome, Some(CliBiome::Tidepool));
                assert_eq!(format, "json");
                assert_eq!(out, Some(PathBuf::from("exports/stability.json")));
            }
            other => panic!("Expected StabilityAudit, got {:?}", other),
        }
    }

    #[test]
    fn cli_parses_enrichment_sweep_subcommand() {
        let parsed = Cli::try_parse_from([
            "trophic-hearth",
            "enrichment-sweep",
            "--biome",
            "kelp",
            "--delta-temp-c",
            "2.5",
            "--seconds",
            "20",
            "--format",
            "csv",
            "--out",
            "exports/enrichment.csv",
        ])
        .expect("clap parses enrichment-sweep");
        match parsed.command {
            Some(Commands::EnrichmentSweep {
                biome,
                delta_temp_c,
                seconds,
                dt,
                format,
                out,
            }) => {
                assert_eq!(biome, Some(CliBiome::Kelp));
                assert!((delta_temp_c - 2.5).abs() < 1e-5);
                assert!((seconds - 20.0).abs() < 1e-5);
                assert!((dt - 0.05).abs() < 1e-5);
                assert_eq!(format, "csv");
                assert_eq!(out, Some(PathBuf::from("exports/enrichment.csv")));
            }
            other => panic!("Expected EnrichmentSweep, got {:?}", other),
        }
    }

    #[test]
    fn cli_parses_ena_audit_subcommand() {
        let parsed = Cli::try_parse_from([
            "trophic-hearth",
            "ena-audit",
            "--biome",
            "coral",
            "--format",
            "json",
            "--out",
            "exports/ena.json",
        ])
        .expect("clap parses ena-audit");
        match parsed.command {
            Some(Commands::EnaAudit { biome, format, out }) => {
                assert_eq!(biome, Some(CliBiome::Coral));
                assert_eq!(format, "json");
                assert_eq!(out, Some(PathBuf::from("exports/ena.json")));
            }
            other => panic!("Expected EnaAudit, got {:?}", other),
        }
    }
}
