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

//! Ecological Network Analysis (ENA): Ulanowicz (1986, 2004) Ascendency, Overhead,
//! Development Capacity, Window-of-Vitality Robustness, Finn Cycling Index (FCI) via
//! the Leontief structure matrix `N = (I - G)^-1`, and effective trophic positions.

use crate::cascade_sweep::csv_escape;
use crate::stability::StabilityRegime;
use crate::trophic::{BiomeKind, TrophicEnergyLedger, TrophicFlowNetwork, TrophicWebParams};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const N_COMP: usize = 6; // [L0, L1, L2, L3, L4, Detritus]
const N_EXT: usize = 8; // 0 = External Input, 1..=6 = Compartments, 7 = Respiration/Export

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnaBiomeRow {
    pub biome_title: String,
    pub biome_short: String,
    pub regime_code: String,
    pub regime_label: String,
    pub total_system_throughput: f64,
    pub average_mutual_information_bits: f64,
    pub ascendency: f64,
    pub overhead: f64,
    pub development_capacity: f64,
    pub relative_ascendency_ratio: f64,
    pub ulanowicz_robustness: f64,
    pub finn_cycling_index: f64,
    pub detrital_to_grazing_ratio: f64,
    pub apex_trophic_position: f64,
    pub mean_lindeman_te_pct: f64,
    pub in_window_of_vitality: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnaAuditReport {
    pub schema_version: String,
    pub biome_count: usize,
    pub mean_relative_ascendency_intact: f64,
    pub mean_relative_ascendency_keystone: f64,
    pub mean_finn_cycling_index_intact: f64,
    pub mean_finn_cycling_index_keystone: f64,
    pub mean_robustness_intact: f64,
    pub window_of_vitality_count: usize,
    pub rows: Vec<EnaBiomeRow>,
}

/// Solves `(I - G)^-1` via Gauss-Jordan elimination with partial pivoting in pure safe Rust.
/// Returns `None` if the matrix is singular.
pub fn invert_leontief_matrix(g: &[[f64; N_COMP]; N_COMP]) -> Option<[[f64; N_COMP]; N_COMP]> {
    let mut a = [[0.0_f64; N_COMP]; N_COMP];
    let mut inv = [[0.0_f64; N_COMP]; N_COMP];
    for i in 0..N_COMP {
        for j in 0..N_COMP {
            a[i][j] = if i == j { 1.0 - g[i][j] } else { -g[i][j] };
        }
        inv[i][i] = 1.0;
    }

    for col in 0..N_COMP {
        let mut pivot_row = col;
        let mut pivot_abs = a[col][col].abs();
        for r in (col + 1)..N_COMP {
            let v = a[r][col].abs();
            if v > pivot_abs {
                pivot_abs = v;
                pivot_row = r;
            }
        }
        if pivot_abs < 1e-12 || !pivot_abs.is_finite() {
            return None;
        }
        if pivot_row != col {
            a.swap(col, pivot_row);
            inv.swap(col, pivot_row);
        }
        let diag = a[col][col];
        for j in 0..N_COMP {
            a[col][j] /= diag;
            inv[col][j] /= diag;
        }
        for r in 0..N_COMP {
            if r == col {
                continue;
            }
            let factor = a[r][col];
            if factor.abs() > 0.0 {
                for j in 0..N_COMP {
                    a[r][j] -= factor * a[col][j];
                    inv[r][j] -= factor * inv[col][j];
                }
            }
        }
    }
    Some(inv)
}

/// Evaluates Ulanowicz ENA (TST, AMI, A, Phi, C, A/C, Robustness), Finn Cycling Index (FCI),
/// detrital-to-grazing ratio, and effective trophic positions from a 6-compartment flow network.
fn analyze_flow_network(
    biome: BiomeKind,
    regime: StabilityRegime,
    net: &TrophicFlowNetwork,
) -> EnaBiomeRow {
    // Extended 8x8 matrix: 0 = External Input, 1..=6 = [L0..L4, Detritus], 7 = Respiration/Export
    let mut ext = [[0.0_f64; N_EXT]; N_EXT];
    for i in 0..N_COMP {
        ext[0][i + 1] = net.inputs[i].max(0.0);
        ext[i + 1][7] = net.respiration[i].max(0.0);
        for j in 0..N_COMP {
            ext[i + 1][j + 1] = net.flows[i][j].max(0.0);
        }
    }

    let mut row_sum = [0.0_f64; N_EXT];
    let mut col_sum = [0.0_f64; N_EXT];
    let mut tst = 0.0_f64;
    for i in 0..N_EXT {
        for j in 0..N_EXT {
            let v = ext[i][j];
            row_sum[i] += v;
            col_sum[j] += v;
            tst += v;
        }
    }

    let mut ami = 0.0_f64;
    let mut cap_h = 0.0_f64;
    if tst > 1e-12 {
        for i in 0..N_EXT {
            for j in 0..N_EXT {
                let t_ij = ext[i][j];
                if t_ij > 1e-12 {
                    let p_ij = t_ij / tst;
                    cap_h -= p_ij * p_ij.log2();
                    let denom = row_sum[i] * col_sum[j];
                    if denom > 1e-18 {
                        let ratio = (t_ij * tst) / denom;
                        if ratio > 1e-12 {
                            ami += p_ij * ratio.log2();
                        }
                    }
                }
            }
        }
    }
    let ami_bits = ami.max(0.0);
    let development_capacity = (tst * cap_h).max(0.0);
    let ascendency = (tst * ami_bits).min(development_capacity);
    let overhead = (development_capacity - ascendency).max(0.0);
    let relative_ascendency_ratio = if development_capacity > 1e-12 {
        (ascendency / development_capacity).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let ulanowicz_robustness = if relative_ascendency_ratio > 1e-12 && relative_ascendency_ratio < 1.0
    {
        -relative_ascendency_ratio * relative_ascendency_ratio.ln()
    } else {
        0.0
    };
    // Ulanowicz (2009) empirical Window of Vitality: A/C in [0.22, 0.52]
    let in_window_of_vitality = (0.22..=0.52).contains(&relative_ascendency_ratio);

    // Finn Cycling Index (FCI) using Leontief fractional-inflow matrix G[i][j] = T[i][j] / T_j
    let mut throughflow = [0.0_f64; N_COMP];
    for i in 0..N_COMP {
        let inflow = net.inputs[i] + (0..N_COMP).map(|k| net.flows[k][i]).sum::<f64>();
        let outflow = net.respiration[i] + (0..N_COMP).map(|k| net.flows[i][k]).sum::<f64>();
        throughflow[i] = inflow.max(outflow);
    }
    let mut g_mat = [[0.0_f64; N_COMP]; N_COMP];
    for i in 0..N_COMP {
        for j in 0..N_COMP {
            if throughflow[j] > 1e-12 {
                // Clamp spectral contribution strictly < 1 for numerical stability on transient states
                g_mat[i][j] = (net.flows[i][j] / throughflow[j]).clamp(0.0, 0.98);
            }
        }
    }
    let total_comp_throughflow: f64 = throughflow.iter().sum();
    let finn_cycling_index = if total_comp_throughflow > 1e-12 {
        if let Some(leontief) = invert_leontief_matrix(&g_mat) {
            let mut cycled = 0.0_f64;
            for i in 0..N_COMP {
                let n_ii = leontief[i][i].max(1.0);
                let re_i = ((n_ii - 1.0) / n_ii).clamp(0.0, 1.0);
                cycled += throughflow[i] * re_i;
            }
            (cycled / total_comp_throughflow).clamp(0.0, 0.999)
        } else {
            0.0
        }
    } else {
        0.0
    };

    // Detrital-to-grazing ratio (T[Detritus->L0] / T[L1->L2])
    let grazing_flux = net.flows[1][2];
    let detrital_flux = net.flows[5][0];
    let detrital_to_grazing_ratio = if grazing_flux > 1e-9 {
        detrital_flux / grazing_flux
    } else {
        0.0
    };

    // Effective Trophic Positions: TP(L1)=1.0, TP(Detritus)=1.0, TP(L0)=2.0, then weighted diet
    let tp_1 = 1.0_f64;
    let tp_det = 1.0_f64;
    let tp_0 = 1.0 + tp_det; // Decomposers feeding on detritus
    let tp_2 = 1.0 + tp_1; // Primary consumers feeding on L1
    let in_3 = net.flows[2][3] + net.flows[0][3];
    let tp_3 = if in_3 > 1e-12 {
        1.0 + (net.flows[2][3] * tp_2 + net.flows[0][3] * tp_0) / in_3
    } else {
        3.0
    };
    let in_4 = net.flows[2][4] + net.flows[3][4];
    let apex_trophic_position = if in_4 > 1e-12 {
        1.0 + (net.flows[2][4] * tp_2 + net.flows[3][4] * tp_3) / in_4
    } else {
        4.0
    };

    // Mean Lindeman transfer efficiency across L1->L2, L2->(L3+L4), L3->L4
    let te_12 = if net.inputs[1] > 1e-9 {
        (net.flows[1][2] / net.inputs[1]).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let te_23 = if net.flows[1][2] > 1e-9 {
        ((net.flows[2][3] + net.flows[2][4]) / net.flows[1][2]).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let te_34 = if in_3 > 1e-9 {
        (net.flows[3][4] / in_3).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mean_lindeman_te_pct = ((te_12 + te_23 + te_34) / 3.0) * 100.0;

    EnaBiomeRow {
        biome_title: biome.title().to_string(),
        biome_short: biome.short_name().to_string(),
        regime_code: regime.code().to_string(),
        regime_label: regime.label().to_string(),
        total_system_throughput: tst,
        average_mutual_information_bits: ami_bits,
        ascendency,
        overhead,
        development_capacity,
        relative_ascendency_ratio,
        ulanowicz_robustness,
        finn_cycling_index,
        detrital_to_grazing_ratio,
        apex_trophic_position,
        mean_lindeman_te_pct,
        in_window_of_vitality,
    }
}

/// Evaluates Ulanowicz ENA & Finn Cycling Index for a single biome and regime at baseline state.
pub fn evaluate_biome_ena(biome: BiomeKind, regime: StabilityRegime) -> EnaBiomeRow {
    let params = TrophicWebParams::for_biome(biome);
    let base = TrophicEnergyLedger::baseline_for_biome(biome);
    let d_kcal = TrophicEnergyLedger::baseline_detritus_g(biome)
        * TrophicEnergyLedger::KCAL_PER_G_DETRITUS;
    let net = params.eval_flow_network(
        biome,
        base,
        d_kcal,
        params.gpp_star,
        1.0,
        regime == StabilityRegime::KeystoneRemoved,
        0.05,
    );
    analyze_flow_network(biome, regime, &net)
}

/// Runs Ulanowicz ENA & Finn Cycling Index across one biome or all 9 biomes for Intact vs Keystone Removed regimes.
pub fn run_ena_audit(biome_filter: Option<BiomeKind>) -> EnaAuditReport {
    let biomes: Vec<BiomeKind> = match biome_filter {
        Some(b) => vec![b],
        None => BiomeKind::ALL.to_vec(),
    };
    let mut rows = Vec::with_capacity(biomes.len() * StabilityRegime::ALL.len());
    for biome in &biomes {
        for regime in StabilityRegime::ALL {
            rows.push(evaluate_biome_ena(*biome, regime));
        }
    }

    let intact_rows: Vec<&EnaBiomeRow> = rows
        .iter()
        .filter(|r| r.regime_code == StabilityRegime::BaselineIntact.code())
        .collect();
    let keystone_rows: Vec<&EnaBiomeRow> = rows
        .iter()
        .filter(|r| r.regime_code == StabilityRegime::KeystoneRemoved.code())
        .collect();

    let mean_of = |slice: &[&EnaBiomeRow], f: fn(&EnaBiomeRow) -> f64| -> f64 {
        if slice.is_empty() {
            0.0
        } else {
            slice.iter().map(|r| f(r)).sum::<f64>() / (slice.len() as f64)
        }
    };

    let window_of_vitality_count = rows.iter().filter(|r| r.in_window_of_vitality).count();

    EnaAuditReport {
        schema_version: "trophic_hearth_ena_audit_v1".to_string(),
        biome_count: biomes.len(),
        mean_relative_ascendency_intact: mean_of(&intact_rows, |r| r.relative_ascendency_ratio),
        mean_relative_ascendency_keystone: mean_of(&keystone_rows, |r| r.relative_ascendency_ratio),
        mean_finn_cycling_index_intact: mean_of(&intact_rows, |r| r.finn_cycling_index),
        mean_finn_cycling_index_keystone: mean_of(&keystone_rows, |r| r.finn_cycling_index),
        mean_robustness_intact: mean_of(&intact_rows, |r| r.ulanowicz_robustness),
        window_of_vitality_count,
        rows,
    }
}

pub fn format_ena_audit_csv(report: &EnaAuditReport) -> String {
    let mut out = String::from(
        "biome_short,biome_title,regime_code,regime_label,tst,ami_bits,ascendency,overhead,development_capacity,relative_ascendency,ulanowicz_robustness,finn_cycling_index,detrital_grazing_ratio,apex_trophic_position,mean_lindeman_te_pct,in_window_of_vitality\n",
    );
    for r in &report.rows {
        out.push_str(&format!(
            "{},{},{},{},{:.4},{:.5},{:.4},{:.4},{:.4},{:.5},{:.5},{:.5},{:.4},{:.4},{:.3},{}\n",
            csv_escape(&r.biome_short),
            csv_escape(&r.biome_title),
            csv_escape(&r.regime_code),
            csv_escape(&r.regime_label),
            r.total_system_throughput,
            r.average_mutual_information_bits,
            r.ascendency,
            r.overhead,
            r.development_capacity,
            r.relative_ascendency_ratio,
            r.ulanowicz_robustness,
            r.finn_cycling_index,
            r.detrital_to_grazing_ratio,
            r.apex_trophic_position,
            r.mean_lindeman_te_pct,
            r.in_window_of_vitality
        ));
    }
    out
}

pub fn format_ena_audit_table(report: &EnaAuditReport) -> String {
    let mut out = format!(
        "TrophicHearth Ecological Network Analysis (ENA) — {} biome(s) | Intact mean A/C={:.3}, FCI={:.3}, Robustness={:.3}\n",
        report.biome_count,
        report.mean_relative_ascendency_intact,
        report.mean_finn_cycling_index_intact,
        report.mean_robustness_intact
    );
    out.push_str(&format!(
        "{:<14} {:<18} {:>9} {:>7} {:>7} {:>7} {:>7} {:>6} {:>6}\n",
        "Biome", "Regime", "TST", "A/C", "Robust", "FCI", "D:G", "TP_L4", "TE%"
    ));
    out.push_str(&"-".repeat(86));
    out.push('\n');
    for r in &report.rows {
        out.push_str(&format!(
            "{:<14} {:<18} {:>9.2} {:>7.3} {:>7.3} {:>7.3} {:>7.2} {:>6.2} {:>5.1}%\n",
            r.biome_short,
            r.regime_label,
            r.total_system_throughput,
            r.relative_ascendency_ratio,
            r.ulanowicz_robustness,
            r.finn_cycling_index,
            r.detrital_to_grazing_ratio,
            r.apex_trophic_position,
            r.mean_lindeman_te_pct
        ));
    }
    out
}

pub fn export_ena_audit_files(
    out_dir: &Path,
    biome_filter: Option<BiomeKind>,
) -> Result<(PathBuf, PathBuf, EnaAuditReport), String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("failed to create {}: {e}", out_dir.display()))?;
    let report = run_ena_audit(biome_filter);
    let json_path = out_dir.join("trophic_ena_audit.json");
    let csv_path = out_dir.join("trophic_ena_audit.csv");
    let json_body = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("failed to serialize ENA audit JSON: {e}"))?;
    let csv_body = format_ena_audit_csv(&report);
    fs::write(&json_path, json_body)
        .map_err(|e| format!("failed to write {}: {e}", json_path.display()))?;
    fs::write(&csv_path, csv_body)
        .map_err(|e| format!("failed to write {}: {e}", csv_path.display()))?;
    Ok((json_path, csv_path, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leontief_matrix_inverse_satisfies_identity() {
        let mut g = [[0.0_f64; N_COMP]; N_COMP];
        g[0][1] = 0.25;
        g[1][2] = 0.40;
        g[2][0] = 0.20;
        g[5][0] = 0.35;
        g[0][5] = 0.30;
        let inv = invert_leontief_matrix(&g).expect("Leontief matrix must be invertible");
        for i in 0..N_COMP {
            for j in 0..N_COMP {
                let mut sum = 0.0;
                for k in 0..N_COMP {
                    let a_ik = if i == k { 1.0 - g[i][k] } else { -g[i][k] };
                    sum += a_ik * inv[k][j];
                }
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!(
                    (sum - expected).abs() < 1e-10,
                    "Residual at ({i},{j}): {sum} vs {expected}"
                );
            }
        }
    }

    #[test]
    fn ena_audit_all_nine_biomes_satisfies_conservation_and_bounds() {
        let report = run_ena_audit(None);
        assert_eq!(report.biome_count, 9);
        assert_eq!(report.rows.len(), 18);
        for row in &report.rows {
            assert!(row.total_system_throughput > 0.0);
            assert!(row.development_capacity > 0.0);
            assert!(
                (row.ascendency + row.overhead - row.development_capacity).abs() < 1e-9,
                "C = A + Phi violated for {}",
                row.biome_short
            );
            assert!(
                row.relative_ascendency_ratio > 0.0 && row.relative_ascendency_ratio < 1.0,
                "A/C out of (0,1) for {}: {}",
                row.biome_short,
                row.relative_ascendency_ratio
            );
            assert!(
                row.finn_cycling_index >= 0.0 && row.finn_cycling_index < 1.0,
                "FCI out of [0,1) for {}: {}",
                row.biome_short,
                row.finn_cycling_index
            );
            assert!(
                row.apex_trophic_position >= 3.0 && row.apex_trophic_position <= 4.1,
                "Unexpected apex TP for {}: {}",
                row.biome_short,
                row.apex_trophic_position
            );
        }
        let csv = format_ena_audit_csv(&report);
        assert_eq!(csv.lines().count(), 19);
        let table = format_ena_audit_table(&report);
        assert!(table.contains("Ecological Network Analysis"));
    }
}
