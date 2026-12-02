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

//! Paradox of Enrichment (Rosenzweig 1971) & Arrhenius Q10 Thermal Warming
//! bifurcation sweep across the coupled 6-compartment Rosenzweig-MacArthur ODEs.

use crate::cascade_sweep::csv_escape;
use crate::stability::{compute_trophic_jacobian_at, real_matrix_eigenvalues_6x6};
use crate::trophic::{BiomeKind, TrophicEnergyLedger, TrophicWebParams};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Standard nutrient/GPP enrichment multipliers spanning oligotrophic depletion to eutrophication.
pub const DEFAULT_ENRICHMENT_FACTORS: [f32; 6] = [0.6, 1.0, 1.4, 1.8, 2.2, 2.8];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnrichmentSweepRow {
    pub biome_title: String,
    pub biome_short: String,
    pub enrichment_factor: f32,
    pub delta_temp_c: f32,
    pub gpp_scale: f32,
    pub consumer_q10_drive: f32,
    pub final_l1_kcal: f32,
    pub final_l2_kcal: f32,
    pub final_l3_kcal: f32,
    pub final_l4_kcal: f32,
    pub l2_oscillation_cv_pct: f32,
    pub l1_excursion_amplitude_pct: f32,
    pub min_apex_biomass_ratio: f32,
    pub endpoint_dom_real_eig_s: f64,
    pub endpoint_oscillation_period_s: Option<f64>,
    pub regime_class: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnrichmentBiomeSummary {
    pub biome_title: String,
    pub biome_short: String,
    pub baseline_l4_kcal: f32,
    pub enriched_max_l4_kcal: f32,
    pub peak_l2_cv_pct: f32,
    pub min_apex_ratio_across_sweep: f32,
    pub destabilizing_enrichment_factor: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnrichmentSweepReport {
    pub schema_version: String,
    pub delta_temp_c: f32,
    pub duration_s: f32,
    pub dt_s: f32,
    pub biome_count: usize,
    pub mean_l2_cv_baseline_pct: f32,
    pub mean_l2_cv_max_enriched_pct: f32,
    pub summaries: Vec<EnrichmentBiomeSummary>,
    pub rows: Vec<EnrichmentSweepRow>,
}

fn ledger_for_biome(biome: BiomeKind) -> TrophicEnergyLedger {
    let base = TrophicEnergyLedger::baseline_for_biome(biome);
    TrophicEnergyLedger {
        biomass_kcal: base,
        detritus_pool_g: TrophicEnergyLedger::baseline_detritus_g(biome),
        mineral_nutrient_pool_mg: TrophicEnergyLedger::baseline_mineral_mg(biome),
        biomass_history: vec![base; 24],
        ..Default::default()
    }
}

/// Evaluates metabolic Q10 temperature scaling (`Q10_prod = 1.4`, `Q10_cons = 2.0`).
/// Consumer metabolic demand increases faster with warming than primary production.
pub fn metabolic_q10_scales(enrichment_factor: f32, delta_temp_c: f32) -> (f32, f32) {
    let dt_c = delta_temp_c.clamp(-6.0, 12.0);
    let enrich = enrichment_factor.clamp(0.1, 6.0);
    let prod_q10 = 1.4_f32.powf(dt_c / 10.0);
    let cons_q10 = 2.0_f32.powf(dt_c / 10.0);
    (enrich * prod_q10, cons_q10)
}

fn evaluate_enrichment_point(
    biome: BiomeKind,
    enrichment_factor: f32,
    delta_temp_c: f32,
    duration_s: f32,
    dt_s: f32,
) -> EnrichmentSweepRow {
    let dur = duration_s.clamp(4.0, 180.0);
    let dt = dt_s.clamp(0.01, 0.2);
    let steps = ((dur / dt).ceil() as usize).max(4);
    let window_start = steps / 2;

    let params = TrophicWebParams::for_biome(biome);
    let base = TrophicEnergyLedger::baseline_for_biome(biome);
    let (gpp_scale, consumer_drive) = metabolic_q10_scales(enrichment_factor, delta_temp_c);

    let mut ledger = ledger_for_biome(biome);
    // Apply a tiny symmetry-breaking perturbation to test limit-cycle excitability
    ledger.biomass_kcal[2] *= 1.02;

    let mut l1_window = Vec::with_capacity(steps - window_start);
    let mut l2_window = Vec::with_capacity(steps - window_start);
    let mut min_l4_ratio = (ledger.biomass_kcal[4] / base[4].max(1.0)).max(0.0);

    for step in 0..steps {
        let gpp_step = params.gpp_star * gpp_scale * dt;
        ledger.step_trophic_ode(biome, gpp_step, consumer_drive, dt);
        let l4_ratio = (ledger.biomass_kcal[4] / base[4].max(1.0)).max(0.0);
        if l4_ratio < min_l4_ratio {
            min_l4_ratio = l4_ratio;
        }
        if step >= window_start {
            l1_window.push(ledger.biomass_kcal[1]);
            l2_window.push(ledger.biomass_kcal[2]);
        }
    }

    let l2_mean = if l2_window.is_empty() {
        1.0
    } else {
        (l2_window.iter().sum::<f32>() / l2_window.len() as f32).max(1e-6)
    };
    let l2_var = if l2_window.len() > 1 {
        l2_window
            .iter()
            .map(|&v| {
                let d = v - l2_mean;
                d * d
            })
            .sum::<f32>()
            / (l2_window.len() as f32)
    } else {
        0.0
    };
    let l2_cv_pct = (l2_var.sqrt() / l2_mean) * 100.0;

    let l1_min = l1_window.iter().copied().fold(f32::INFINITY, f32::min);
    let l1_max = l1_window.iter().copied().fold(0.0_f32, f32::max);
    let l1_mean = if l1_window.is_empty() {
        1.0
    } else {
        (l1_window.iter().sum::<f32>() / l1_window.len() as f32).max(1e-6)
    };
    let l1_amp_pct = if l1_min.is_finite() {
        ((l1_max - l1_min).max(0.0) / l1_mean) * 100.0
    } else {
        0.0
    };

    let y_end = [
        f64::from(ledger.biomass_kcal[0]),
        f64::from(ledger.biomass_kcal[1]),
        f64::from(ledger.biomass_kcal[2]),
        f64::from(ledger.biomass_kcal[3]),
        f64::from(ledger.biomass_kcal[4]),
        f64::from(ledger.detritus_kcal()),
    ];
    let jac_end = compute_trophic_jacobian_at(biome, y_end, gpp_scale, consumer_drive, false);
    let eigs = real_matrix_eigenvalues_6x6(jac_end);
    let (dom_re, dom_im) = eigs
        .iter()
        .copied()
        .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.abs().total_cmp(&b.1.abs())))
        .unwrap_or((0.0, 0.0));

    let osc_period = if dom_im.abs() > 1.0e-5 {
        Some(((std::f64::consts::TAU / dom_im.abs()) * 100.0).round() / 100.0)
    } else {
        None
    };

    let regime_class = if min_l4_ratio < 0.25 {
        "Apex Bottleneck Risk"
    } else if l2_cv_pct >= 2.0 || dom_re > 1.0e-4 {
        "Limit-Cycle / Hopf Unstable"
    } else if enrichment_factor < 0.99 {
        "Oligotrophic Damped"
    } else {
        "Stable Equilibrium"
    };

    EnrichmentSweepRow {
        biome_title: biome.title().to_string(),
        biome_short: biome.short_name().to_string(),
        enrichment_factor: (enrichment_factor * 100.0).round() / 100.0,
        delta_temp_c: (delta_temp_c * 100.0).round() / 100.0,
        gpp_scale: (gpp_scale * 1000.0).round() / 1000.0,
        consumer_q10_drive: (consumer_drive * 1000.0).round() / 1000.0,
        final_l1_kcal: (ledger.biomass_kcal[1] * 100.0).round() / 100.0,
        final_l2_kcal: (ledger.biomass_kcal[2] * 100.0).round() / 100.0,
        final_l3_kcal: (ledger.biomass_kcal[3] * 100.0).round() / 100.0,
        final_l4_kcal: (ledger.biomass_kcal[4] * 100.0).round() / 100.0,
        l2_oscillation_cv_pct: (l2_cv_pct * 100.0).round() / 100.0,
        l1_excursion_amplitude_pct: (l1_amp_pct * 100.0).round() / 100.0,
        min_apex_biomass_ratio: (min_l4_ratio * 1000.0).round() / 1000.0,
        endpoint_dom_real_eig_s: (dom_re * 10000.0).round() / 10000.0,
        endpoint_oscillation_period_s: osc_period,
        regime_class: regime_class.to_string(),
    }
}

/// Runs a Paradox of Enrichment (`0.6x..2.8x` GPP) & Q10 thermal metabolic warming sweep
/// across a single biome or all 9 `BiomeKind::ALL` ecosystems.
pub fn run_enrichment_bifurcation_sweep(
    biome_filter: Option<BiomeKind>,
    delta_temp_c: f32,
    duration_s: f32,
    dt_s: f32,
) -> EnrichmentSweepReport {
    let biomes: Vec<BiomeKind> = match biome_filter {
        Some(b) => vec![b],
        None => BiomeKind::ALL.to_vec(),
    };
    let dur = duration_s.clamp(4.0, 180.0);
    let dt = dt_s.clamp(0.01, 0.2);

    let mut rows = Vec::with_capacity(biomes.len() * DEFAULT_ENRICHMENT_FACTORS.len());
    let mut summaries = Vec::with_capacity(biomes.len());

    for &biome in &biomes {
        let mut biome_rows = Vec::with_capacity(DEFAULT_ENRICHMENT_FACTORS.len());
        for &factor in &DEFAULT_ENRICHMENT_FACTORS {
            biome_rows.push(evaluate_enrichment_point(biome, factor, delta_temp_c, dur, dt));
        }
        let baseline_l4 = biome_rows
            .iter()
            .find(|r| (r.enrichment_factor - 1.0).abs() < 0.05)
            .map(|r| r.final_l4_kcal)
            .unwrap_or(0.0);
        let enriched_max_l4 = biome_rows
            .last()
            .map(|r| r.final_l4_kcal)
            .unwrap_or(0.0);
        let peak_l2_cv_pct = biome_rows
            .iter()
            .map(|r| r.l2_oscillation_cv_pct)
            .fold(0.0_f32, f32::max);
        let min_apex_ratio = biome_rows
            .iter()
            .map(|r| r.min_apex_biomass_ratio)
            .fold(f32::INFINITY, f32::min);
        let destab = biome_rows
            .iter()
            .find(|r| r.l2_oscillation_cv_pct >= 2.0 || r.endpoint_dom_real_eig_s > 1.0e-4)
            .map(|r| r.enrichment_factor);

        summaries.push(EnrichmentBiomeSummary {
            biome_title: biome.title().to_string(),
            biome_short: biome.short_name().to_string(),
            baseline_l4_kcal: baseline_l4,
            enriched_max_l4_kcal: enriched_max_l4,
            peak_l2_cv_pct: (peak_l2_cv_pct * 100.0).round() / 100.0,
            min_apex_ratio_across_sweep: if min_apex_ratio.is_finite() {
                min_apex_ratio
            } else {
                0.0
            },
            destabilizing_enrichment_factor: destab,
        });
        rows.extend(biome_rows);
    }

    let base_cvs: Vec<f32> = rows
        .iter()
        .filter(|r| (r.enrichment_factor - 1.0).abs() < 0.05)
        .map(|r| r.l2_oscillation_cv_pct)
        .collect();
    let max_cvs: Vec<f32> = summaries.iter().map(|s| s.peak_l2_cv_pct).collect();

    let mean_base = if base_cvs.is_empty() {
        0.0
    } else {
        base_cvs.iter().sum::<f32>() / base_cvs.len() as f32
    };
    let mean_max = if max_cvs.is_empty() {
        0.0
    } else {
        max_cvs.iter().sum::<f32>() / max_cvs.len() as f32
    };

    EnrichmentSweepReport {
        schema_version: "trophic_hearth_enrichment_sweep_v1".to_string(),
        delta_temp_c: (delta_temp_c * 100.0).round() / 100.0,
        duration_s: dur,
        dt_s: dt,
        biome_count: biomes.len(),
        mean_l2_cv_baseline_pct: (mean_base * 100.0).round() / 100.0,
        mean_l2_cv_max_enriched_pct: (mean_max * 100.0).round() / 100.0,
        summaries,
        rows,
    }
}

pub fn format_enrichment_sweep_table(report: &EnrichmentSweepReport) -> String {
    let mut out = format!(
        "=== TrophicHearth Paradox of Enrichment & Q10 Warming Sweep (dT={:+.1}C, dur={:.1}s) ===\n",
        report.delta_temp_c, report.duration_s
    );
    out.push_str(&format!(
        "Biomes: {} | Mean L2 CV @ 1.0x: {:.2}% | Mean Peak L2 CV: {:.2}%\n",
        report.biome_count, report.mean_l2_cv_baseline_pct, report.mean_l2_cv_max_enriched_pct
    ));
    out.push_str(
        "Biome                | Enrich |   L1 kcal |  L2 kcal |  L4 kcal | L2 CV% | Re(lam_max) | Regime\n",
    );
    out.push_str(
        "---------------------+--------+-----------+----------+----------+--------+-------------+-----------------------------\n",
    );
    for r in &report.rows {
        out.push_str(&format!(
            "{:<20} | {:>5.1}x | {:>9.1} | {:>8.1} | {:>8.1} | {:>6.2} | {:>+11.4} | {}\n",
            r.biome_short,
            r.enrichment_factor,
            r.final_l1_kcal,
            r.final_l2_kcal,
            r.final_l4_kcal,
            r.l2_oscillation_cv_pct,
            r.endpoint_dom_real_eig_s,
            r.regime_class
        ));
    }
    out
}

pub fn format_enrichment_sweep_csv(report: &EnrichmentSweepReport) -> String {
    let mut out = String::from(
        "biome_title,biome_short,enrichment_factor,delta_temp_c,gpp_scale,consumer_q10_drive,final_l1_kcal,final_l2_kcal,final_l3_kcal,final_l4_kcal,l2_oscillation_cv_pct,l1_excursion_amplitude_pct,min_apex_biomass_ratio,endpoint_dom_real_eig_s,endpoint_oscillation_period_s,regime_class\n",
    );
    for r in &report.rows {
        let period_str = r
            .endpoint_oscillation_period_s
            .map(|v| format!("{v:.2}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "{},{},{:.2},{:.2},{:.3},{:.3},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.3},{:.4},{},{}\n",
            csv_escape(&r.biome_title),
            csv_escape(&r.biome_short),
            r.enrichment_factor,
            r.delta_temp_c,
            r.gpp_scale,
            r.consumer_q10_drive,
            r.final_l1_kcal,
            r.final_l2_kcal,
            r.final_l3_kcal,
            r.final_l4_kcal,
            r.l2_oscillation_cv_pct,
            r.l1_excursion_amplitude_pct,
            r.min_apex_biomass_ratio,
            r.endpoint_dom_real_eig_s,
            period_str,
            csv_escape(&r.regime_class),
        ));
    }
    out
}

pub fn export_enrichment_sweep_files(
    out_dir: &Path,
    biome_filter: Option<BiomeKind>,
    delta_temp_c: f32,
    duration_s: f32,
    dt_s: f32,
) -> Result<(PathBuf, PathBuf, EnrichmentSweepReport), String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed creating enrichment sweep folder {}: {e}", out_dir.display()))?;
    let report = run_enrichment_bifurcation_sweep(biome_filter, delta_temp_c, duration_s, dt_s);
    let json_path = out_dir.join("trophic_enrichment_sweep.json");
    let csv_path = out_dir.join("trophic_enrichment_sweep.csv");

    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("Enrichment sweep JSON serialization error: {e}"))?;
    fs::write(&json_path, json)
        .map_err(|e| format!("Failed writing {}: {e}", json_path.display()))?;
    fs::write(&csv_path, format_enrichment_sweep_csv(&report))
        .map_err(|e| format!("Failed writing {}: {e}", csv_path.display()))?;

    Ok((json_path, csv_path, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrichment_sweep_covers_all_9_biomes_and_tracks_gpp_biomass_scaling() {
        let rep = run_enrichment_bifurcation_sweep(None, 0.0, 20.0, 0.05);
        assert_eq!(rep.biome_count, 9);
        assert_eq!(rep.summaries.len(), 9);
        assert_eq!(rep.rows.len(), 9 * DEFAULT_ENRICHMENT_FACTORS.len());

        for s in &rep.summaries {
            assert!(s.baseline_l4_kcal > 0.0);
            assert!(
                s.enriched_max_l4_kcal > s.baseline_l4_kcal,
                "Enriching GPP to 2.8x in {} should raise apex biomass ({} -> {})",
                s.biome_short,
                s.baseline_l4_kcal,
                s.enriched_max_l4_kcal
            );
        }
        assert!(rep.rows.iter().all(|r| r.endpoint_dom_real_eig_s.is_finite()));
    }

    #[test]
    fn thermal_warming_increases_consumer_q10_drive_over_producers() {
        let (gpp_0, cons_0) = metabolic_q10_scales(1.0, 0.0);
        assert!((gpp_0 - 1.0).abs() < 1e-6);
        assert!((cons_0 - 1.0).abs() < 1e-6);

        let (gpp_warm, cons_warm) = metabolic_q10_scales(1.0, 4.0);
        assert!(gpp_warm > 1.0 && cons_warm > gpp_warm);

        let cool = run_enrichment_bifurcation_sweep(
            Some(BiomeKind::PacificKelpForest),
            0.0,
            18.0,
            0.05,
        );
        let warm = run_enrichment_bifurcation_sweep(
            Some(BiomeKind::PacificKelpForest),
            4.0,
            18.0,
            0.05,
        );
        assert_eq!(cool.rows.len(), DEFAULT_ENRICHMENT_FACTORS.len());
        assert_eq!(warm.rows.len(), DEFAULT_ENRICHMENT_FACTORS.len());
        assert!(warm.rows[1].consumer_q10_drive > cool.rows[1].consumer_q10_drive);
    }

    #[test]
    fn enrichment_sweep_csv_and_json_roundtrip() {
        let rep = run_enrichment_bifurcation_sweep(
            Some(BiomeKind::RockyIntertidalTidepool),
            2.0,
            16.0,
            0.05,
        );
        let table = format_enrichment_sweep_table(&rep);
        assert!(table.contains("Tidepool"));
        let csv = format_enrichment_sweep_csv(&rep);
        assert!(csv.starts_with("biome_title,biome_short,enrichment_factor,"));
        assert_eq!(csv.lines().count(), DEFAULT_ENRICHMENT_FACTORS.len() + 1);

        let json = serde_json::to_string_pretty(&rep).expect("serialize enrichment sweep");
        let parsed: EnrichmentSweepReport =
            serde_json::from_str(&json).expect("deserialize enrichment sweep");
        assert_eq!(parsed.rows.len(), DEFAULT_ENRICHMENT_FACTORS.len());
        assert!((parsed.delta_temp_c - 2.0).abs() < 1e-4);
    }
}
