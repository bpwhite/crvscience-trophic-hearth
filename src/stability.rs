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

//! Coupled 6-compartment trophic ODE Jacobian, May (1972) complexity-stability,
//! Hessenberg-QR eigenvalue spectrum, and Neubert–Caswell (1997) reactivity analyzer.

use crate::cascade_sweep::csv_escape;
use crate::trophic::{BiomeKind, TrophicEnergyLedger, TrophicWebParams};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const DIM: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StabilityRegime {
    BaselineIntact,
    KeystoneRemoved,
}

impl StabilityRegime {
    pub const ALL: [Self; 2] = [Self::BaselineIntact, Self::KeystoneRemoved];

    pub fn code(self) -> &'static str {
        match self {
            Self::BaselineIntact => "baseline_intact",
            Self::KeystoneRemoved => "keystone_removed",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BaselineIntact => "Intact Food Web",
            Self::KeystoneRemoved => "Keystone Removed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrophicStabilityRow {
    pub biome_title: String,
    pub biome_short: String,
    pub regime_code: String,
    pub regime_label: String,
    pub dominant_real_eigenvalue_s: f64,
    pub dominant_imag_eigenvalue_rad_s: f64,
    pub is_asymptotically_stable: bool,
    pub return_time_s: Option<f64>,
    pub oscillation_period_s: Option<f64>,
    pub neubert_caswell_reactivity_s: f64,
    pub is_reactive: bool,
    pub may_complexity_index: f64,
    pub mean_self_damping_s: f64,
    pub apex_to_producer_biomass_ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrophicStabilityReport {
    pub schema_version: String,
    pub biome_count: usize,
    pub mean_reactivity_intact_s: f64,
    pub mean_reactivity_keystone_s: f64,
    pub reactive_regimes_count: usize,
    pub stable_regimes_count: usize,
    pub rows: Vec<TrophicStabilityRow>,
}

/// Evaluates the 6-compartment ODE right-hand side `[dL0, dL1, dL2, dL3, dL4, dDetritus_kcal]`
/// at state `y = [L0, L1, L2, L3, L4, Detritus_kcal]` under scaled GPP and metabolic drive.
fn eval_ode_rhs_scaled(
    biome: BiomeKind,
    params: &TrophicWebParams,
    y: [f64; DIM],
    gpp_scale: f32,
    activity_drive: f32,
    keystone_removed: bool,
) -> [f64; DIM] {
    let b = [
        y[0].max(0.0) as f32,
        y[1].max(0.0) as f32,
        y[2].max(0.0) as f32,
        y[3].max(0.0) as f32,
        y[4].max(0.0) as f32,
    ];
    let d_kcal = y[5].max(0.0) as f32;
    let flux = params.eval_fluxes(
        biome,
        b,
        d_kcal,
        params.gpp_star * gpp_scale.max(0.0),
        activity_drive,
        keystone_removed,
        0.05,
    );
    [
        f64::from(flux.db[0]),
        f64::from(flux.db[1]),
        f64::from(flux.db[2]),
        f64::from(flux.db[3]),
        f64::from(flux.db[4]),
        f64::from(flux.dd_kcal),
    ]
}

/// Computes the 6x6 central finite-difference Jacobian `J[i][j] = d(f_i)/d(y_j)`
/// around an arbitrary operating point `y0` with scaled GPP and metabolic drive.
pub fn compute_trophic_jacobian_at(
    biome: BiomeKind,
    y0: [f64; DIM],
    gpp_scale: f32,
    activity_drive: f32,
    keystone_removed: bool,
) -> [[f64; DIM]; DIM] {
    let params = TrophicWebParams::for_biome(biome);
    let mut jac = [[0.0_f64; DIM]; DIM];
    for j in 0..DIM {
        let eps = (y0[j].abs() * 1.0e-4).max(1.0e-3);
        let mut yp = y0;
        let mut ym = y0;
        yp[j] += eps;
        ym[j] = (ym[j] - eps).max(0.0);
        let denom = (yp[j] - ym[j]).max(1.0e-9);
        let fp = eval_ode_rhs_scaled(biome, &params, yp, gpp_scale, activity_drive, keystone_removed);
        let fm = eval_ode_rhs_scaled(biome, &params, ym, gpp_scale, activity_drive, keystone_removed);
        for i in 0..DIM {
            jac[i][j] = (fp[i] - fm[i]) / denom;
        }
    }
    jac
}

/// Computes the 6x6 central finite-difference Jacobian `J[i][j] = d(f_i)/d(y_j)`
/// around the biome's baseline biomass and detritus state.
pub fn compute_trophic_jacobian(biome: BiomeKind, keystone_removed: bool) -> [[f64; DIM]; DIM] {
    let base = TrophicEnergyLedger::baseline_for_biome(biome);
    let d0 = f64::from(TrophicEnergyLedger::baseline_detritus_g(biome))
        * f64::from(TrophicEnergyLedger::KCAL_PER_G_DETRITUS);
    let y0 = [
        f64::from(base[0]),
        f64::from(base[1]),
        f64::from(base[2]),
        f64::from(base[3]),
        f64::from(base[4]),
        d0,
    ];
    compute_trophic_jacobian_at(biome, y0, 1.0, 1.0, keystone_removed)
}

/// Exact Jacobi symmetric eigensolver returning sorted descending eigenvalues of `sym`.
fn jacobi_symmetric_eigenvalues(mut a: [[f64; DIM]; DIM]) -> [f64; DIM] {
    for _ in 0..96 {
        let mut p = 0;
        let mut q = 1;
        let mut max_off = 0.0_f64;
        for i in 0..DIM {
            for j in (i + 1)..DIM {
                let v = a[i][j].abs();
                if v > max_off {
                    max_off = v;
                    p = i;
                    q = j;
                }
            }
        }
        if max_off < 1.0e-12 {
            break;
        }
        let app = a[p][p];
        let aqq = a[q][q];
        let apq = a[p][q];
        let tau = (aqq - app) / (2.0 * apq);
        let t = if tau >= 0.0 {
            1.0 / (tau + (1.0 + tau * tau).sqrt())
        } else {
            -1.0 / (-tau + (1.0 + tau * tau).sqrt())
        };
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;

        a[p][p] = app - t * apq;
        a[q][q] = aqq + t * apq;
        a[p][q] = 0.0;
        a[q][p] = 0.0;

        for r in 0..DIM {
            if r != p && r != q {
                let arp = a[r][p];
                let arq = a[r][q];
                a[r][p] = c * arp - s * arq;
                a[p][r] = a[r][p];
                a[r][q] = s * arp + c * arq;
                a[q][r] = a[r][q];
            }
        }
    }

    let mut evals = [0.0_f64; DIM];
    for i in 0..DIM {
        evals[i] = a[i][i];
    }
    evals.sort_by(|x, y| y.total_cmp(x));
    evals
}

/// Reduces a `DIM x DIM` real matrix to upper Hessenberg form via Householder reflections.
fn to_upper_hessenberg(mut a: [[f64; DIM]; DIM]) -> [[f64; DIM]; DIM] {
    for k in 0..(DIM - 2) {
        let mut norm2 = 0.0_f64;
        for i in (k + 1)..DIM {
            norm2 += a[i][k] * a[i][k];
        }
        let norm = norm2.sqrt();
        if norm < 1.0e-15 {
            continue;
        }
        let alpha = if a[k + 1][k] >= 0.0 { -norm } else { norm };
        let mut v = [0.0_f64; DIM];
        v[k + 1] = a[k + 1][k] - alpha;
        for i in (k + 2)..DIM {
            v[i] = a[i][k];
        }
        let mut v_norm2 = 0.0_f64;
        for i in (k + 1)..DIM {
            v_norm2 += v[i] * v[i];
        }
        if v_norm2 < 1.0e-24 {
            continue;
        }
        let beta = 2.0 / v_norm2;

        // Left reflection: A := (I - beta v v^T) A
        for j in k..DIM {
            let mut dot = 0.0_f64;
            for i in (k + 1)..DIM {
                dot += v[i] * a[i][j];
            }
            for i in (k + 1)..DIM {
                a[i][j] -= beta * dot * v[i];
            }
        }
        // Right reflection: A := A (I - beta v v^T)
        for i in 0..DIM {
            let mut dot = 0.0_f64;
            for j in (k + 1)..DIM {
                dot += a[i][j] * v[j];
            }
            for j in (k + 1)..DIM {
                a[i][j] -= beta * dot * v[j];
            }
        }
        for i in (k + 2)..DIM {
            a[i][k] = 0.0;
        }
    }
    a
}

/// Computes all `DIM` complex eigenvalues `(re, im)` of a `6x6` real matrix
/// via Hessenberg reduction followed by shifted QR iteration & 2x2 block extraction.
pub fn real_matrix_eigenvalues_6x6(mat: [[f64; DIM]; DIM]) -> Vec<(f64, f64)> {
    let mut h = to_upper_hessenberg(mat);
    let mut eigs = Vec::with_capacity(DIM);
    let mut n = DIM;
    let mut iter_count = 0usize;

    while n > 0 {
        if n == 1 {
            eigs.push((h[0][0], 0.0));
            break;
        }
        if n == 2 {
            push_2x2_eigenvalues(&h, 0, &mut eigs);
            break;
        }

        // Deflation check on subdiagonal
        let mut l = n - 1;
        while l > 0 {
            let s = h[l - 1][l - 1].abs() + h[l][l].abs();
            let tol = 1.0e-12 * s.max(1.0e-8);
            if h[l][l - 1].abs() <= tol {
                h[l][l - 1] = 0.0;
                break;
            }
            l -= 1;
        }

        if l == n - 1 {
            eigs.push((h[n - 1][n - 1], 0.0));
            n -= 1;
            iter_count = 0;
            continue;
        }
        if l == n - 2 {
            push_2x2_eigenvalues(&h, n - 2, &mut eigs);
            n -= 2;
            iter_count = 0;
            continue;
        }

        iter_count += 1;
        if iter_count > 400 {
            // Fallback: extract remaining diagonal/2x2 blocks cleanly
            let mut idx = n;
            while idx > 0 {
                if idx >= 2 && h[idx - 1][idx - 2].abs() > 1.0e-10 {
                    push_2x2_eigenvalues(&h, idx - 2, &mut eigs);
                    idx -= 2;
                } else {
                    eigs.push((h[idx - 1][idx - 1], 0.0));
                    idx -= 1;
                }
            }
            break;
        }

        // Wilkinson shift from trailing 2x2 block (or exceptional shift every 15 iters)
        let shift = if iter_count % 15 == 0 {
            h[n - 1][n - 1] + 0.75 * (h[n - 1][n - 2].abs() + h[n - 2][n - 1].abs())
        } else {
            let a = h[n - 2][n - 2];
            let b = h[n - 2][n - 1];
            let c = h[n - 1][n - 2];
            let d = h[n - 1][n - 1];
            let tr = a + d;
            let det = a * d - b * c;
            let disc = tr * tr - 4.0 * det;
            if disc >= 0.0 {
                let sdisc = disc.sqrt();
                let r1 = 0.5 * (tr + sdisc);
                let r2 = 0.5 * (tr - sdisc);
                if (r1 - d).abs() < (r2 - d).abs() {
                    r1
                } else {
                    r2
                }
            } else {
                0.5 * tr
            }
        };

        for i in l..n {
            h[i][i] -= shift;
        }

        // Givens QR step on active submatrix [l..n]
        let mut cs = [1.0_f64; DIM];
        let mut sn = [0.0_f64; DIM];
        for k in l..(n - 1) {
            let x = h[k][k];
            let y = h[k + 1][k];
            let r = x.hypot(y);
            if r > 1.0e-18 {
                let c = x / r;
                let s = y / r;
                cs[k] = c;
                sn[k] = s;
                for j in k..n {
                    let t1 = h[k][j];
                    let t2 = h[k + 1][j];
                    h[k][j] = c * t1 + s * t2;
                    h[k + 1][j] = -s * t1 + c * t2;
                }
                h[k + 1][k] = 0.0;
            }
        }
        for k in l..(n - 1) {
            let c = cs[k];
            let s = sn[k];
            let row_lim = (k + 3).min(n);
            for i in l..row_lim {
                let t1 = h[i][k];
                let t2 = h[i][k + 1];
                h[i][k] = c * t1 + s * t2;
                h[i][k + 1] = -s * t1 + c * t2;
            }
        }

        for i in l..n {
            h[i][i] += shift;
        }
    }

    eigs
}

fn push_2x2_eigenvalues(h: &[[f64; DIM]; DIM], i: usize, out: &mut Vec<(f64, f64)>) {
    let a = h[i][i];
    let b = h[i][i + 1];
    let c = h[i + 1][i];
    let d = h[i + 1][i + 1];
    let tr = a + d;
    let det = a * d - b * c;
    let disc = tr * tr - 4.0 * det;
    if disc >= 0.0 {
        let s = disc.sqrt();
        out.push((0.5 * (tr + s), 0.0));
        out.push((0.5 * (tr - s), 0.0));
    } else {
        let im = 0.5 * (-disc).sqrt();
        out.push((0.5 * tr, im));
        out.push((0.5 * tr, -im));
    }
}

pub fn evaluate_biome_stability(biome: BiomeKind, regime: StabilityRegime) -> TrophicStabilityRow {
    let keystone_removed = regime == StabilityRegime::KeystoneRemoved;
    let jac = compute_trophic_jacobian(biome, keystone_removed);

    // Symmetric Hermitian part H(J) = 0.5 * (J + J^T) for Neubert-Caswell reactivity
    let mut sym = [[0.0_f64; DIM]; DIM];
    for i in 0..DIM {
        for j in 0..DIM {
            sym[i][j] = 0.5 * (jac[i][j] + jac[j][i]);
        }
    }
    let sym_eigs = jacobi_symmetric_eigenvalues(sym);
    let reactivity = sym_eigs[0];

    let eigs = real_matrix_eigenvalues_6x6(jac);
    let (dom_re, dom_im) = eigs
        .iter()
        .copied()
        .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.abs().total_cmp(&b.1.abs())))
        .unwrap_or((0.0, 0.0));

    let is_stable = dom_re < -1.0e-7;
    let return_time_s = if is_stable {
        Some(((-1.0 / dom_re) * 100.0).round() / 100.0)
    } else {
        None
    };
    let oscillation_period_s = if dom_im.abs() > 1.0e-5 {
        Some(((std::f64::consts::TAU / dom_im.abs()) * 100.0).round() / 100.0)
    } else {
        None
    };

    // May (1972) complexity: sigma * sqrt(S * C) from off-diagonal Jacobian elements
    let mut off_sum2 = 0.0_f64;
    let mut off_nonzero = 0usize;
    let mut diag_sum = 0.0_f64;
    for i in 0..DIM {
        diag_sum += jac[i][i];
        for j in 0..DIM {
            if i != j {
                let v = jac[i][j];
                if v.abs() > 1.0e-8 {
                    off_sum2 += v * v;
                    off_nonzero += 1;
                }
            }
        }
    }
    let n_off = (DIM * (DIM - 1)) as f64;
    let connectance = (off_nonzero as f64) / n_off;
    let sigma = if off_nonzero > 0 {
        (off_sum2 / off_nonzero as f64).sqrt()
    } else {
        0.0
    };
    let may_complexity = sigma * ((DIM as f64) * connectance).sqrt();
    let mean_self_damping = -diag_sum / (DIM as f64);

    let base = TrophicEnergyLedger::baseline_for_biome(biome);
    let apex_to_prod = f64::from(base[4]) / f64::from(base[1].max(1.0));

    TrophicStabilityRow {
        biome_title: biome.title().to_string(),
        biome_short: biome.short_name().to_string(),
        regime_code: regime.code().to_string(),
        regime_label: regime.label().to_string(),
        dominant_real_eigenvalue_s: (dom_re * 10000.0).round() / 10000.0,
        dominant_imag_eigenvalue_rad_s: (dom_im.abs() * 10000.0).round() / 10000.0,
        is_asymptotically_stable: is_stable,
        return_time_s,
        oscillation_period_s,
        neubert_caswell_reactivity_s: (reactivity * 10000.0).round() / 10000.0,
        is_reactive: reactivity > 0.0,
        may_complexity_index: (may_complexity * 10000.0).round() / 10000.0,
        mean_self_damping_s: (mean_self_damping * 10000.0).round() / 10000.0,
        apex_to_producer_biomass_ratio: (apex_to_prod * 10000.0).round() / 10000.0,
    }
}

/// Runs a Jacobian stability, May-complexity, and Neubert–Caswell reactivity audit
/// comparing Intact vs. Keystone-Removed regimes across one or all 9 biomes.
pub fn run_trophic_stability_audit(biome_filter: Option<BiomeKind>) -> TrophicStabilityReport {
    let biomes: Vec<BiomeKind> = match biome_filter {
        Some(b) => vec![b],
        None => BiomeKind::ALL.to_vec(),
    };

    let mut rows = Vec::with_capacity(biomes.len() * StabilityRegime::ALL.len());
    for &b in &biomes {
        for &reg in &StabilityRegime::ALL {
            rows.push(evaluate_biome_stability(b, reg));
        }
    }

    let intact_reac: Vec<f64> = rows
        .iter()
        .filter(|r| r.regime_code == StabilityRegime::BaselineIntact.code())
        .map(|r| r.neubert_caswell_reactivity_s)
        .collect();
    let keystone_reac: Vec<f64> = rows
        .iter()
        .filter(|r| r.regime_code == StabilityRegime::KeystoneRemoved.code())
        .map(|r| r.neubert_caswell_reactivity_s)
        .collect();

    let mean_intact = if intact_reac.is_empty() {
        0.0
    } else {
        intact_reac.iter().sum::<f64>() / intact_reac.len() as f64
    };
    let mean_keystone = if keystone_reac.is_empty() {
        0.0
    } else {
        keystone_reac.iter().sum::<f64>() / keystone_reac.len() as f64
    };

    let reactive_regimes_count = rows.iter().filter(|r| r.is_reactive).count();
    let stable_regimes_count = rows.iter().filter(|r| r.is_asymptotically_stable).count();

    TrophicStabilityReport {
        schema_version: "trophic_hearth_stability_audit_v1".to_string(),
        biome_count: biomes.len(),
        mean_reactivity_intact_s: (mean_intact * 10000.0).round() / 10000.0,
        mean_reactivity_keystone_s: (mean_keystone * 10000.0).round() / 10000.0,
        reactive_regimes_count,
        stable_regimes_count,
        rows,
    }
}

pub fn format_stability_audit_csv(report: &TrophicStabilityReport) -> String {
    let mut out = String::from(
        "biome_short,biome_title,regime_code,regime_label,dominant_real_eigenvalue_s,dominant_imag_eigenvalue_rad_s,is_asymptotically_stable,return_time_s,oscillation_period_s,neubert_caswell_reactivity_s,is_reactive,may_complexity_index,mean_self_damping_s,apex_to_producer_biomass_ratio\n",
    );
    for r in &report.rows {
        let rt = r
            .return_time_s
            .map(|v| format!("{v:.2}"))
            .unwrap_or_default();
        let osc = r
            .oscillation_period_s
            .map(|v| format!("{v:.2}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{},{:.4},{:.4},{},{},{},{:.4},{},{:.4},{:.4},{:.4}\n",
            csv_escape(&r.biome_short),
            csv_escape(&r.biome_title),
            csv_escape(&r.regime_code),
            csv_escape(&r.regime_label),
            r.dominant_real_eigenvalue_s,
            r.dominant_imag_eigenvalue_rad_s,
            r.is_asymptotically_stable,
            rt,
            osc,
            r.neubert_caswell_reactivity_s,
            r.is_reactive,
            r.may_complexity_index,
            r.mean_self_damping_s,
            r.apex_to_producer_biomass_ratio,
        ));
    }
    out
}

pub fn format_stability_audit_table(report: &TrophicStabilityReport) -> String {
    let mut out = format!(
        "TrophicHearth Jacobian Stability & Neubert-Caswell Reactivity Audit ({} biome(s))\n",
        report.biome_count
    );
    out.push_str(&format!(
        "Mean Reactivity (Intact): {:+.4} s^-1 | Mean Reactivity (Keystone Removed): {:+.4} s^-1 | Stable Regimes: {}/{}\n",
        report.mean_reactivity_intact_s,
        report.mean_reactivity_keystone_s,
        report.stable_regimes_count,
        report.rows.len()
    ));
    out.push_str(
        "Biome               | Regime           | Re(lam_max) | Return (s) | Reactivity | May s*sqrt(SC) | L4/L1\n",
    );
    out.push_str(
        "--------------------+------------------+-------------+------------+------------+----------------+-------\n",
    );
    for r in &report.rows {
        let rt = r
            .return_time_s
            .map(|v| format!("{v:>8.2}"))
            .unwrap_or_else(|| "     inf".to_string());
        out.push_str(&format!(
            "{:<19} | {:<16} | {:>+11.4} | {} | {:>+10.4} | {:>14.4} | {:.4}\n",
            r.biome_short,
            r.regime_label,
            r.dominant_real_eigenvalue_s,
            rt,
            r.neubert_caswell_reactivity_s,
            r.may_complexity_index,
            r.apex_to_producer_biomass_ratio
        ));
    }
    out
}

pub fn export_stability_audit_files(
    out_dir: impl AsRef<Path>,
    biome_filter: Option<BiomeKind>,
) -> Result<(PathBuf, PathBuf, TrophicStabilityReport), String> {
    let dir = out_dir.as_ref();
    fs::create_dir_all(dir).map_err(|e| format!("Create export dir failed: {e}"))?;
    let report = run_trophic_stability_audit(biome_filter);
    let json_path = dir.join("trophic_stability_audit.json");
    let csv_path = dir.join("trophic_stability_audit.csv");

    let json_txt = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("Stability audit JSON serialize error: {e}"))?;
    fs::write(&json_path, json_txt)
        .map_err(|e| format!("Write stability audit JSON failed: {e}"))?;
    let csv_txt = format_stability_audit_csv(&report);
    fs::write(&csv_path, csv_txt)
        .map_err(|e| format!("Write stability audit CSV failed: {e}"))?;

    Ok((json_path, csv_path, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hessenberg_qr_recovers_exact_damped_oscillator_and_diagonal_spectrum() {
        // Block-diagonal matrix with known eigenvalues:
        // [-2, -3, -0.5 +/- 2i, -1 +/- 0.5i]
        let mat = [
            [-2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.0, -3.0, 0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, -0.5, 2.0, 0.0, 0.0],
            [0.0, 0.0, -2.0, -0.5, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, -1.0, 0.5],
            [0.0, 0.0, 0.0, 0.0, -0.5, -1.0],
        ];
        let mut eigs = real_matrix_eigenvalues_6x6(mat);
        eigs.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)));
        assert_eq!(eigs.len(), 6);
        assert!((eigs[0].0 - (-0.5)).abs() < 1.0e-8);
        assert!((eigs[0].1.abs() - 2.0).abs() < 1.0e-8);
        assert!((eigs[2].0 - (-1.0)).abs() < 1.0e-8);
        assert!((eigs[2].1.abs() - 0.5).abs() < 1.0e-8);
        assert!((eigs[4].0 - (-2.0)).abs() < 1.0e-8);
        assert!((eigs[5].0 - (-3.0)).abs() < 1.0e-8);
    }

    #[test]
    fn neubert_caswell_reactivity_bounds_dominant_real_eigenvalue() {
        // Mathematical theorem (Neubert & Caswell 1997): Re(lambda_max(J)) <= lambda_max(H(J))
        for biome in BiomeKind::ALL {
            for regime in StabilityRegime::ALL {
                let row = evaluate_biome_stability(biome, regime);
                assert!(
                    row.neubert_caswell_reactivity_s + 1.0e-3 >= row.dominant_real_eigenvalue_s,
                    "Reactivity ({}) must bound Re(lambda_max) ({}) for {:?} {:?}",
                    row.neubert_caswell_reactivity_s,
                    row.dominant_real_eigenvalue_s,
                    biome,
                    regime
                );
                assert!(row.may_complexity_index > 0.0);
                assert!(row.mean_self_damping_s.is_finite());
            }
        }
    }

    #[test]
    fn nine_biome_stability_audit_exports_valid_csv_and_json() {
        let rep = run_trophic_stability_audit(None);
        assert_eq!(rep.biome_count, 9);
        assert_eq!(rep.rows.len(), 18);
        assert!(rep.stable_regimes_count > 0);

        let csv = format_stability_audit_csv(&rep);
        assert!(csv.starts_with("biome_short,biome_title,regime_code,"));
        assert_eq!(csv.lines().count(), 19);
        assert!(csv.contains("keystone_removed"));

        let json = serde_json::to_string_pretty(&rep).expect("serialize stability audit");
        let parsed: TrophicStabilityReport =
            serde_json::from_str(&json).expect("deserialize stability audit");
        assert_eq!(parsed.rows.len(), 18);
    }
}
