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

use crate::audio::{export_ambient_soundscape_wav, BioacousticEngine};
use crate::cascade_sweep::{export_cascade_sweep_files, CascadeSensitivityReport};
use crate::ena::{export_ena_audit_files, run_ena_audit, EnaAuditReport};
use crate::enrichment::{
    export_enrichment_sweep_files, run_enrichment_bifurcation_sweep, EnrichmentSweepReport,
};
use crate::events::StochasticEventKind;
use crate::persistence::{PersistenceStore, SaveSlotSummary, TrophicSnapshotV1};
use crate::renderer::{render_rainforest_viewport, CameraPreset, DioramaCamera};
use crate::stability::{
    export_stability_audit_files, run_trophic_stability_audit, TrophicStabilityReport,
};
use crate::trophic::{BiomeKind, TrophicEnergyLedger, TrophicFocus, TrophicStratum};
use crate::world::RainforestWorld;
use egui::{Color32, RichText, Sense};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrophicPaletteAction {
    SwitchBiome(BiomeKind),
    SetFocus(TrophicFocus),
    CameraPreset(CameraPreset),
    ToggleKeystone,
    ToggleFluxArcs,
    TogglePause,
    ToggleHearthMode,
    ToggleMute,
    RunCascadeSweepAllBiomes,
    RunCascadeSweepActiveBiome,
    InspectStabilityAudit,
    ExportStabilityAuditAllBiomes,
    InspectEnrichmentSweep,
    ExportEnrichmentSweepAllBiomes,
    InspectEnaAudit,
    ExportEnaAuditAllBiomes,
}

fn fuzzy_trophic_score(query: &str, candidate: &str) -> Option<i32> {
    let q: Vec<char> = query.trim().to_ascii_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }
    let cand_lower = candidate.to_ascii_lowercase();
    if let Some(pos) = cand_lower.find(&q.iter().collect::<String>()) {
        return Some(200 - pos as i32);
    }
    let mut qi = 0usize;
    let mut score = 0i32;
    let mut prev_match = false;
    for ch in cand_lower.chars() {
        if qi < q.len() && ch == q[qi] {
            score += if prev_match { 12 } else { 5 };
            prev_match = true;
            qi += 1;
        } else {
            prev_match = false;
        }
    }
    if qi == q.len() {
        Some(score)
    } else {
        None
    }
}

pub struct TrophicHearthApp {
    pub world: RainforestWorld,
    pub camera: DioramaCamera,
    pub audio: BioacousticEngine,
    pub store: Option<PersistenceStore>,
    pub slots_cache: Vec<SaveSlotSummary>,
    pub paused: bool,
    pub sim_speed: f32,
    pub zen_hearth_mode: bool,
    pub show_inspector_drawer: bool,
    pub show_about_window: bool,
    pub selected_organism_id: Option<u32>,
    pub slot_name_input: String,
    pub status_banner: String,
    pub show_command_palette: bool,
    pub command_palette_query: String,
    pub command_palette_selected: usize,
    pub palette_focus_pending: bool,
    pub export_dir_input: String,
    pub last_cascade_report: Option<CascadeSensitivityReport>,
    pub show_stability_modal: bool,
    pub last_stability_report: Option<TrophicStabilityReport>,
    pub show_enrichment_modal: bool,
    pub enrichment_delta_temp_c: f32,
    pub last_enrichment_report: Option<EnrichmentSweepReport>,
    pub show_ena_modal: bool,
    pub last_ena_report: Option<EnaAuditReport>,
    last_frame: Instant,
}

impl TrophicHearthApp {
    pub fn new(
        _cc: &eframe::CreationContext<'_>,
        world: RainforestWorld,
        db_path: Option<PathBuf>,
        hearth_mode: bool,
    ) -> Self {
        let store = db_path.and_then(|p| PersistenceStore::open(&p).ok());
        let slots_cache = store
            .as_ref()
            .and_then(|s| s.list_slots().ok())
            .unwrap_or_default();

        Self {
            world,
            camera: DioramaCamera::default(),
            audio: BioacousticEngine::new(true),
            store,
            slots_cache,
            paused: false,
            sim_speed: 1.0,
            zen_hearth_mode: hearth_mode,
            show_inspector_drawer: !hearth_mode,
            show_about_window: false,
            selected_organism_id: None,
            slot_name_input: "trophic_snapshot_01".to_string(),
            status_banner: String::new(),
            show_command_palette: false,
            command_palette_query: String::new(),
            command_palette_selected: 0,
            palette_focus_pending: false,
            export_dir_input: "exports".to_string(),
            last_cascade_report: None,
            show_stability_modal: false,
            last_stability_report: None,
            show_enrichment_modal: false,
            enrichment_delta_temp_c: 0.0,
            last_enrichment_report: None,
            show_ena_modal: false,
            last_ena_report: None,
            last_frame: Instant::now(),
        }
    }

    pub fn new_headless(world: RainforestWorld, hearth_mode: bool) -> Self {
        let store = PersistenceStore::open_in_memory().ok();
        let slots_cache = store
            .as_ref()
            .and_then(|s| s.list_slots().ok())
            .unwrap_or_default();
        let mut audio = BioacousticEngine::new(false);
        audio.muted = true;

        Self {
            world,
            camera: DioramaCamera::default(),
            audio,
            store,
            slots_cache,
            paused: true,
            sim_speed: 1.0,
            zen_hearth_mode: hearth_mode,
            show_inspector_drawer: !hearth_mode,
            show_about_window: false,
            selected_organism_id: None,
            slot_name_input: "trophic_snapshot_01".to_string(),
            status_banner: String::new(),
            show_command_palette: false,
            command_palette_query: String::new(),
            command_palette_selected: 0,
            palette_focus_pending: false,
            export_dir_input: "exports".to_string(),
            last_cascade_report: None,
            show_stability_modal: false,
            last_stability_report: None,
            show_enrichment_modal: false,
            enrichment_delta_temp_c: 0.0,
            last_enrichment_report: None,
            show_ena_modal: false,
            last_ena_report: None,
            last_frame: Instant::now(),
        }
    }

    fn switch_biome(&mut self, biome: BiomeKind) {
        if self.world.biome != biome {
            let seed = self.world.rng_seed;
            self.world = RainforestWorld::new_for_biome(biome, seed);
            self.selected_organism_id = None;
            self.camera.snap_to_preset(CameraPreset::SideDiorama);
            self.status_banner = format!("Biome: {}", biome.title());
        }
    }

    pub fn export_cascade_sweep(&mut self, active_only: bool) {
        let dir = if self.export_dir_input.trim().is_empty() {
            "exports"
        } else {
            self.export_dir_input.trim()
        };
        let filter = if active_only {
            Some(self.world.biome)
        } else {
            None
        };
        match export_cascade_sweep_files(dir, filter, 12.0, 0.05) {
            Ok((jp, cp, rep)) => {
                self.status_banner = format!(
                    "Cascade Sweep ({} biome(s)): Intact {:.1} vs Keystone-Removed {:.1} (delta {:+.1}) -> {} & {}",
                    rep.biome_count,
                    rep.mean_resilience_intact,
                    rep.mean_resilience_keystone_removed,
                    rep.keystone_vulnerability_delta,
                    jp.display(),
                    cp.display()
                );
                self.last_cascade_report = Some(rep);
            }
            Err(err) => {
                self.status_banner = format!("Cascade sweep export error: {err}");
            }
        }
    }

    pub fn open_stability_audit(&mut self) {
        if self.last_stability_report.is_none() {
            self.last_stability_report = Some(run_trophic_stability_audit(None));
        }
        self.show_stability_modal = true;
    }

    pub fn export_stability_audit(&mut self, active_only: bool) {
        let dir = if self.export_dir_input.trim().is_empty() {
            "exports"
        } else {
            self.export_dir_input.trim()
        };
        let filter = if active_only {
            Some(self.world.biome)
        } else {
            None
        };
        match export_stability_audit_files(dir, filter) {
            Ok((jp, cp, rep)) => {
                self.status_banner = format!(
                    "Stability Audit ({} biome(s)): Intact reactivity {:+.4} vs Keystone {:+.4} s^-1 -> {} & {}",
                    rep.biome_count,
                    rep.mean_reactivity_intact_s,
                    rep.mean_reactivity_keystone_s,
                    jp.display(),
                    cp.display()
                );
                self.last_stability_report = Some(rep);
            }
            Err(err) => {
                self.status_banner = format!("Stability audit export error: {err}");
            }
        }
    }

    pub fn open_enrichment_sweep(&mut self) {
        if self.last_enrichment_report.is_none() {
            self.last_enrichment_report = Some(run_enrichment_bifurcation_sweep(
                None,
                self.enrichment_delta_temp_c,
                20.0,
                0.05,
            ));
        }
        self.show_enrichment_modal = true;
    }

    pub fn export_enrichment_sweep(&mut self, active_only: bool) {
        let dir = if self.export_dir_input.trim().is_empty() {
            "exports"
        } else {
            self.export_dir_input.trim()
        };
        let filter = if active_only {
            Some(self.world.biome)
        } else {
            None
        };
        match export_enrichment_sweep_files(
            std::path::Path::new(dir),
            filter,
            self.enrichment_delta_temp_c,
            20.0,
            0.05,
        ) {
            Ok((jp, cp, rep)) => {
                self.status_banner = format!(
                    "Enrichment Sweep ({} biome(s), dT={:+.1}C): Peak L2 CV {:.2}% -> {} & {}",
                    rep.biome_count,
                    rep.delta_temp_c,
                    rep.mean_l2_cv_max_enriched_pct,
                    jp.display(),
                    cp.display()
                );
                self.last_enrichment_report = Some(rep);
            }
            Err(err) => {
                self.status_banner = format!("Enrichment sweep export error: {err}");
            }
        }
    }

    pub fn open_ena_audit(&mut self) {
        if self.last_ena_report.is_none() {
            self.last_ena_report = Some(run_ena_audit(None));
        }
        self.show_ena_modal = true;
    }

    pub fn export_ena_audit(&mut self, active_only: bool) {
        let dir = if self.export_dir_input.trim().is_empty() {
            "exports"
        } else {
            self.export_dir_input.trim()
        };
        let filter = if active_only {
            Some(self.world.biome)
        } else {
            None
        };
        match export_ena_audit_files(std::path::Path::new(dir), filter) {
            Ok((jp, cp, rep)) => {
                self.status_banner = format!(
                    "ENA Audit ({} biome(s)): Intact A/C {:.3}, FCI {:.3}, Robustness {:.3} -> {} & {}",
                    rep.biome_count,
                    rep.mean_relative_ascendency_intact,
                    rep.mean_finn_cycling_index_intact,
                    rep.mean_robustness_intact,
                    jp.display(),
                    cp.display()
                );
                self.last_ena_report = Some(rep);
            }
            Err(err) => {
                self.status_banner = format!("ENA audit export error: {err}");
            }
        }
    }

    pub fn palette_commands() -> Vec<(&'static str, &'static str, TrophicPaletteAction)> {
        let mut cmds = Vec::new();
        for b in BiomeKind::ALL {
            cmds.push((b.title(), "Biomes", TrophicPaletteAction::SwitchBiome(b)));
        }
        cmds.push(("Lens: All Strata (0)", "Trophic Lens", TrophicPaletteAction::SetFocus(TrophicFocus::AllStrata)));
        for st in TrophicStratum::ALL {
            cmds.push((st.short_label(), "Trophic Lens", TrophicPaletteAction::SetFocus(TrophicFocus::Single(st))));
        }
        cmds.push(("Camera: Side Diorama (1)", "Camera", TrophicPaletteAction::CameraPreset(CameraPreset::SideDiorama)));
        cmds.push(("Camera: Underbrush / Macro (2)", "Camera", TrophicPaletteAction::CameraPreset(CameraPreset::UnderbrushStalkMacro)));
        cmds.push(("Camera: Canopy / Apex (3)", "Camera", TrophicPaletteAction::CameraPreset(CameraPreset::CanopyAmbushPerch)));
        cmds.push(("Camera: Substrate / Decomposers (4)", "Camera", TrophicPaletteAction::CameraPreset(CameraPreset::SoilDecomposerLens)));
        cmds.push(("Cascade: Toggle Keystone Guild Removal (K)", "Simulation", TrophicPaletteAction::ToggleKeystone));
        cmds.push(("Cascade: Toggle 3D Energy-Flux Arcs (F)", "Simulation", TrophicPaletteAction::ToggleFluxArcs));
        cmds.push(("Simulation: Play / Pause (Space)", "Simulation", TrophicPaletteAction::TogglePause));
        cmds.push(("View: Toggle Zen Hearth Mode (Tab)", "View", TrophicPaletteAction::ToggleHearthMode));
        cmds.push(("Audio: Mute / Unmute Bioacoustics (M)", "Audio", TrophicPaletteAction::ToggleMute));
        cmds.push(("Analyze: Cascade Sensitivity Sweep (All 9 Biomes -> JSON/CSV)", "Analysis", TrophicPaletteAction::RunCascadeSweepAllBiomes));
        cmds.push(("Analyze: Cascade Sensitivity Sweep (Active Biome -> JSON/CSV)", "Analysis", TrophicPaletteAction::RunCascadeSweepActiveBiome));
        cmds.push(("Analyze: Inspect 6x6 Jacobian Stability & May-Neubert Reactivity", "Analysis", TrophicPaletteAction::InspectStabilityAudit));
        cmds.push(("Export: Stability & Reactivity Audit (All 9 Biomes -> JSON/CSV)", "Analysis", TrophicPaletteAction::ExportStabilityAuditAllBiomes));
        cmds.push(("Analyze: Paradox of Enrichment & Q10 Thermal Warming Sweep", "Analysis", TrophicPaletteAction::InspectEnrichmentSweep));
        cmds.push(("Export: Enrichment & Warming Bifurcation Sweep (All 9 Biomes -> JSON/CSV)", "Analysis", TrophicPaletteAction::ExportEnrichmentSweepAllBiomes));
        cmds.push(("Analyze: Ulanowicz ENA (Ascendency/Overhead) & Finn Cycling Index (FCI)", "Analysis", TrophicPaletteAction::InspectEnaAudit));
        cmds.push(("Export: Ulanowicz ENA & Finn Cycling Audit (All 9 Biomes -> JSON/CSV)", "Analysis", TrophicPaletteAction::ExportEnaAuditAllBiomes));
        cmds
    }

    pub fn filtered_palette_commands(&self) -> Vec<(&'static str, &'static str, TrophicPaletteAction)> {
        let q = self.command_palette_query.trim();
        let all = Self::palette_commands();
        if q.is_empty() {
            return all;
        }
        let mut scored: Vec<(i32, (&'static str, &'static str, TrophicPaletteAction))> = all
            .into_iter()
            .filter_map(|item| {
                let hay = format!("{} {}", item.1, item.0);
                fuzzy_trophic_score(q, &hay).map(|s| (s, item))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1 .0.cmp(b.1 .0)));
        scored.into_iter().map(|(_, item)| item).collect()
    }

    pub fn execute_palette_action(&mut self, action: TrophicPaletteAction) {
        match action {
            TrophicPaletteAction::SwitchBiome(b) => self.switch_biome(b),
            TrophicPaletteAction::SetFocus(f) => self.world.focus = f,
            TrophicPaletteAction::CameraPreset(p) => self.camera.apply_preset(p),
            TrophicPaletteAction::ToggleKeystone => {
                self.world.ledger.keystone_removed = !self.world.ledger.keystone_removed;
                self.clear_selected_if_removed_keystone();
            }
            TrophicPaletteAction::ToggleFluxArcs => {
                self.world.ledger.show_flux_arcs = !self.world.ledger.show_flux_arcs;
            }
            TrophicPaletteAction::TogglePause => self.paused = !self.paused,
            TrophicPaletteAction::ToggleHearthMode => self.zen_hearth_mode = !self.zen_hearth_mode,
            TrophicPaletteAction::ToggleMute => self.audio.muted = !self.audio.muted,
            TrophicPaletteAction::RunCascadeSweepAllBiomes => self.export_cascade_sweep(false),
            TrophicPaletteAction::RunCascadeSweepActiveBiome => self.export_cascade_sweep(true),
            TrophicPaletteAction::InspectStabilityAudit => self.open_stability_audit(),
            TrophicPaletteAction::ExportStabilityAuditAllBiomes => self.export_stability_audit(false),
            TrophicPaletteAction::InspectEnrichmentSweep => self.open_enrichment_sweep(),
            TrophicPaletteAction::ExportEnrichmentSweepAllBiomes => self.export_enrichment_sweep(false),
            TrophicPaletteAction::InspectEnaAudit => self.open_ena_audit(),
            TrophicPaletteAction::ExportEnaAuditAllBiomes => self.export_ena_audit(false),
        }
    }

    fn cycle_biome(&mut self, step: isize) {
        let len = BiomeKind::ALL.len() as isize;
        let cur = BiomeKind::ALL
            .iter()
            .position(|&b| b == self.world.biome)
            .unwrap_or(0) as isize;
        let next_idx = ((cur + step).rem_euclid(len)) as usize;
        self.switch_biome(BiomeKind::ALL[next_idx]);
    }

    fn clear_selected_if_removed_keystone(&mut self) {
        if self.world.ledger.keystone_removed {
            if let Some(sel_id) = self.selected_organism_id {
                if self
                    .world
                    .organisms
                    .iter()
                    .any(|o| o.id == sel_id && o.species.is_keystone_species())
                {
                    self.selected_organism_id = None;
                }
            }
        }
    }

    pub fn ui_step(&mut self, ctx: &egui::Context, advance_sim: bool) {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_frame).as_secs_f32().min(0.08);
        self.last_frame = now;
        self.camera.step(raw_dt);

        let wants_kb = ctx.wants_keyboard_input();
        let ctrl_k = ctx.input(|i| (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::K));
        if ctrl_k {
            if self.show_command_palette {
                self.show_command_palette = false;
            } else if !wants_kb {
                self.show_command_palette = true;
                self.command_palette_query.clear();
                self.command_palette_selected = 0;
                self.palette_focus_pending = true;
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) && !self.show_command_palette {
            self.show_about_window = !self.show_about_window;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.show_command_palette {
                self.show_command_palette = false;
            } else if self.show_ena_modal {
                self.show_ena_modal = false;
            } else if self.show_enrichment_modal {
                self.show_enrichment_modal = false;
            } else if self.show_stability_modal {
                self.show_stability_modal = false;
            } else if self.show_about_window {
                self.show_about_window = false;
            } else if self.zen_hearth_mode {
                self.zen_hearth_mode = false;
            } else if self.selected_organism_id.is_some() {
                self.selected_organism_id = None;
            }
        }
        let mut tab_toggled_hearth = false;
        if !wants_kb && !self.show_command_palette {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
                self.zen_hearth_mode = !self.zen_hearth_mode;
                tab_toggled_hearth = true;
            }
            let (
                space,
                mute,
                prev_biome,
                next_biome,
                toggle_keystone,
                toggle_flux,
                digit_press,
            ) = ctx.input(|i| {
                let global_no_cmd =
                    !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
                let event_press = |target: egui::Key| -> Option<bool> {
                    for ev in &i.events {
                        if let egui::Event::Key {
                            key,
                            physical_key,
                            pressed: true,
                            modifiers,
                            ..
                        } = ev
                        {
                            if *key == target || *physical_key == Some(target) {
                                let no_cmd =
                                    global_no_cmd && !modifiers.ctrl && !modifiers.alt && !modifiers.command;
                                if no_cmd {
                                    return Some(modifiers.shift || i.modifiers.shift);
                                }
                            }
                        }
                    }
                    None
                };

                let digit = [
                    (egui::Key::Num0, 0_u8),
                    (egui::Key::Num1, 1_u8),
                    (egui::Key::Num2, 2_u8),
                    (egui::Key::Num3, 3_u8),
                    (egui::Key::Num4, 4_u8),
                ]
                .into_iter()
                .find_map(|(k, idx)| event_press(k).map(|sh| (idx, sh)));

                (
                    event_press(egui::Key::Space) == Some(false),
                    event_press(egui::Key::M).is_some(),
                    event_press(egui::Key::OpenBracket).is_some(),
                    event_press(egui::Key::CloseBracket).is_some(),
                    event_press(egui::Key::K).is_some(),
                    event_press(egui::Key::F).is_some(),
                    digit,
                )
            });

            if space {
                self.paused = !self.paused;
            }
            if mute {
                self.audio.muted = !self.audio.muted;
            }
            if prev_biome {
                self.cycle_biome(-1);
            }
            if next_biome {
                self.cycle_biome(1);
            }
            if toggle_keystone {
                self.world.ledger.keystone_removed = !self.world.ledger.keystone_removed;
                self.clear_selected_if_removed_keystone();
            }
            if toggle_flux {
                self.world.ledger.show_flux_arcs = !self.world.ledger.show_flux_arcs;
            }
            if let Some((idx, shift_held)) = digit_press {
                if shift_held {
                    if let Some(st) = TrophicStratum::from_index(idx as usize) {
                        self.world.focus = TrophicFocus::Single(st);
                    }
                } else {
                    match idx {
                        0 => self.world.focus = TrophicFocus::AllStrata,
                        1 => self.camera.apply_preset(CameraPreset::SideDiorama),
                        2 => self.camera.apply_preset(CameraPreset::UnderbrushStalkMacro),
                        3 => self.camera.apply_preset(CameraPreset::CanopyAmbushPerch),
                        4 => self.camera.apply_preset(CameraPreset::SoilDecomposerLens),
                        _ => {}
                    }
                }
            }
        }

        if advance_sim && !self.paused {
            let scaled_dt = raw_dt * self.sim_speed;
            let substeps = ((scaled_dt / 0.04).ceil() as usize).clamp(1, 5);
            let h = scaled_dt / substeps as f32;
            for _ in 0..substeps {
                self.world.step(h);
            }
            for cue in self.world.pending_sounds.drain(..) {
                self.audio.trigger(cue);
            }
        }

        let is_kelp = self.world.biome == BiomeKind::PacificKelpForest;
        let is_coral = self.world.biome == BiomeKind::IndoPacificCoralReef;
        let is_lake = self.world.biome == BiomeKind::TemperateFreshwaterLake;
        let is_vent = self.world.biome == BiomeKind::DeepSeaHydrothermalVent;
        let is_pnw = self.world.biome == BiomeKind::PnwOldGrowthSalmonCreek;
        let is_rift = self.world.biome == BiomeKind::MidwaterPelagicRift;
        let is_tidepool = self.world.biome == BiomeKind::RockyIntertidalTidepool;
        let is_brine = self.world.biome == BiomeKind::ColdSeepBrinePool;

        if !self.zen_hearth_mode {
            egui::TopBottomPanel::top("hearth_top_bar").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("TrophicHearth v0.9.3")
                            .strong()
                            .color(Color32::from_rgb(135, 232, 212)),
                    );
                    ui.separator();

                    // Nine-Biome Switcher (with ecological tooltips & [ / ] cycle)
                    ui.label("Biome:")
                        .on_hover_text("Cycle biomes with [ and ] keys, or click any biome tab.");
                    for biome in BiomeKind::ALL {
                        let active = self.world.biome == biome;
                        if ui
                            .selectable_label(active, biome.short_name())
                            .on_hover_text(biome.hover_tooltip())
                            .clicked()
                        {
                            self.switch_biome(biome);
                        }
                    }

                    ui.separator();
                    let ks_on = !self.world.ledger.keystone_removed;
                    if ui
                        .selectable_label(
                            !ks_on,
                            if ks_on {
                                "Keystone: Intact"
                            } else {
                                "[!] Keystone: Removed"
                            },
                        )
                        .on_hover_text(
                            "Toggle keystone predator/guild removal (Hotkey: K) to induce a Paine (1966) trophic cascade.",
                        )
                        .clicked()
                    {
                        self.world.ledger.keystone_removed = !self.world.ledger.keystone_removed;
                        self.clear_selected_if_removed_keystone();
                    }
                    if ui
                        .selectable_label(self.world.ledger.show_flux_arcs, "Flux Arcs")
                        .on_hover_text(
                            "Toggle calm 3D food-web energy-flux arcs (Hotkey: F) showing kcal transfers from L0 -> L1 -> L2 -> L3 -> L4.",
                        )
                        .clicked()
                    {
                        self.world.ledger.show_flux_arcs = !self.world.ledger.show_flux_arcs;
                    }
                    if ui
                        .button(if self.paused { "Resume" } else { "Pause" })
                        .on_hover_text("Pause or resume simulation (Hotkey: Space).")
                        .clicked()
                    {
                        self.paused = !self.paused;
                    }
                    ui.add(
                        egui::Slider::new(&mut self.sim_speed, 0.25..=4.0)
                            .text("Pace")
                            .fixed_decimals(2),
                    );

                    ui.separator();
                    ui.label("Trophic Lens:")
                        .on_hover_text("Focus trophic stratum (0 = All, Shift+0..4 = L0..L4).");
                    if ui
                        .selectable_label(self.world.focus == TrophicFocus::AllStrata, "All")
                        .on_hover_text("Show all trophic strata (Hotkey: 0).")
                        .clicked()
                    {
                        self.world.focus = TrophicFocus::AllStrata;
                    }
                    for stratum in TrophicStratum::ALL {
                        let [r, g, b] = stratum.badge_rgb();
                        let active = self.world.focus == TrophicFocus::Single(stratum);
                        if ui
                            .selectable_label(
                                active,
                                RichText::new(stratum.short_label())
                                    .color(Color32::from_rgb(r, g, b)),
                            )
                            .on_hover_text(format!(
                                "{} (Hotkey: Shift+{})",
                                stratum.label_for_biome(self.world.biome),
                                stratum.index()
                            ))
                            .clicked()
                        {
                            self.world.focus = TrophicFocus::Single(stratum);
                        }
                    }

                    ui.separator();
                    let mute_lbl = if self.audio.muted {
                        "Unmute"
                    } else {
                        "Sound: On"
                    };
                    if ui
                        .button(mute_lbl)
                        .on_hover_text("Toggle bioacoustic audio (Hotkey: M).")
                        .clicked()
                    {
                        self.audio.muted = !self.audio.muted;
                    }
                    if ui
                        .button("Hearth Mode (Tab)")
                        .on_hover_text("Hide UI chrome for borderless desktop hearth mode (Hotkey: Tab).")
                        .clicked()
                    {
                        self.zen_hearth_mode = true;
                    }
                    if ui.button("Telemetry").clicked() {
                        self.show_inspector_drawer = !self.show_inspector_drawer;
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label(self.world.diurnal.telemetry_summary(self.world.biome));
                    ui.add(
                        egui::Slider::new(&mut self.world.diurnal.hour_of_day, 0.0..=23.99)
                            .text("Solar Hour"),
                    );
                    if ui.small_button("Dawn").clicked() {
                        self.world.diurnal.hour_of_day = 6.25;
                    }
                    if ui.small_button("Noon").clicked() {
                        self.world.diurnal.hour_of_day = 12.0;
                    }
                    if ui.small_button("Dusk").clicked() {
                        self.world.diurnal.hour_of_day = 17.85;
                    }
                    if ui.small_button("Night").clicked() {
                        self.world.diurnal.hour_of_day = 22.5;
                    }

                    ui.separator();
                    ui.label("Camera:");
                    let cam_labels = if is_tidepool {
                        [
                            (CameraPreset::SideDiorama, "Intertidal Bench"),
                            (CameraPreset::UnderbrushStalkMacro, "Pisaster & Mussels"),
                            (CameraPreset::CanopyAmbushPerch, "Oystercatcher & Surf"),
                            (CameraPreset::SoilDecomposerLens, "Anemones & Sculpins"),
                        ]
                    } else if is_brine {
                        [
                            (CameraPreset::SideDiorama, "Brine Lake & Seep"),
                            (CameraPreset::UnderbrushStalkMacro, "Mussel Shoreline"),
                            (CameraPreset::CanopyAmbushPerch, "Eels & Chimaera"),
                            (CameraPreset::SoilDecomposerLens, "Methane Ice Worms"),
                        ]
                    } else if is_rift {
                        [
                            (CameraPreset::SideDiorama, "Rift Canyon"),
                            (CameraPreset::UnderbrushStalkMacro, "Barreleye & Praya"),
                            (CameraPreset::CanopyAmbushPerch, "Whale & DVM Layer"),
                            (CameraPreset::SoilDecomposerLens, "Giant & Vampire Squid"),
                        ]
                    } else if is_pnw {
                        [
                            (CameraPreset::SideDiorama, "Forest & Creek"),
                            (CameraPreset::UnderbrushStalkMacro, "Salmon & Dipper"),
                            (CameraPreset::CanopyAmbushPerch, "Spotted Owl Boughs"),
                            (CameraPreset::SoilDecomposerLens, "Nurse Log & Hyphae"),
                        ]
                    } else if is_vent {
                        [
                            (CameraPreset::SideDiorama, "Black-Smoker Rift"),
                            (CameraPreset::UnderbrushStalkMacro, "Tubeworms & Yeti Crabs"),
                            (CameraPreset::CanopyAmbushPerch, "Plumes & Ghost Shark"),
                            (CameraPreset::SoilDecomposerLens, "Sulfide Fissure"),
                        ]
                    } else if is_lake {
                        [
                            (CameraPreset::SideDiorama, "Split Waterline"),
                            (CameraPreset::UnderbrushStalkMacro, "Pike & Eelgrass"),
                            (CameraPreset::CanopyAmbushPerch, "Waterbirds & Sky"),
                            (CameraPreset::SoilDecomposerLens, "Crayfish & Cobble"),
                        ]
                    } else if is_coral {
                        [
                            (CameraPreset::SideDiorama, "Side Diorama"),
                            (CameraPreset::UnderbrushStalkMacro, "Coral Fore-Reef"),
                            (CameraPreset::CanopyAmbushPerch, "Lagoon & Sharks"),
                            (CameraPreset::SoilDecomposerLens, "Anemone & Clams"),
                        ]
                    } else if is_kelp {
                        [
                            (CameraPreset::SideDiorama, "Side Diorama"),
                            (CameraPreset::UnderbrushStalkMacro, "Rocky Reef"),
                            (CameraPreset::CanopyAmbushPerch, "Otter Canopy"),
                            (CameraPreset::SoilDecomposerLens, "Holdfast & Stars"),
                        ]
                    } else {
                        [
                            (CameraPreset::SideDiorama, "Side Diorama"),
                            (CameraPreset::UnderbrushStalkMacro, "Underbrush"),
                            (CameraPreset::CanopyAmbushPerch, "Canopy"),
                            (CameraPreset::SoilDecomposerLens, "Soil/Ants"),
                        ]
                    };
                    for (preset, name) in cam_labels {
                        if ui
                            .selectable_label(self.camera.preset == preset, name)
                            .clicked()
                        {
                            self.camera.apply_preset(preset);
                        }
                    }
                });
            });

            if self.show_inspector_drawer {
                egui::SidePanel::right("ecological_inspector")
                    .default_width(310.0)
                    .show(ctx, |ui| {
                        ui.heading("Stochastic Events & Cues");
                        ui.horizontal_wrapped(|ui| {
                            if is_tidepool {
                                if ui.small_button("Surf Surge").clicked() {
                                    self.world.trigger_event(StochasticEventKind::TidepoolHighSurfSurge);
                                }
                                if ui.small_button("Pisaster Hunt").clicked() {
                                    self.world.trigger_event(StochasticEventKind::PisasterMusselForage);
                                }
                                if ui.small_button("Sculpin Leap").clicked() {
                                    self.world.trigger_event(StochasticEventKind::SculpinPoolToPoolLeap);
                                }
                                if ui.small_button("Oystercatcher").clicked() {
                                    self.world.trigger_event(StochasticEventKind::OystercatcherLowTideProbe);
                                }
                                if ui.small_button("Anemone Bloom").clicked() {
                                    self.world.trigger_event(StochasticEventKind::AnemoneSubmergeBloom);
                                }
                                if ui.small_button("Hermit Wrack").clicked() {
                                    self.world.trigger_event(StochasticEventKind::HermitCrabWrackScavenge);
                                }
                            } else if is_brine {
                                if ui.small_button("CH4 Bubbles").clicked() {
                                    self.world.trigger_event(StochasticEventKind::MethaneHydrateBubblePlume);
                                }
                                if ui.small_button("Brine Wave").clicked() {
                                    self.world.trigger_event(StochasticEventKind::BrineShorelineInternalWave);
                                }
                                if ui.small_button("Eel Skim").clicked() {
                                    self.world.trigger_event(StochasticEventKind::CutthroatEelBrineSkim);
                                }
                                if ui.small_button("Ice Worms").clicked() {
                                    self.world.trigger_event(StochasticEventKind::IceWormClathrateGraze);
                                }
                                if ui.small_button("Tubeworms").clicked() {
                                    self.world.trigger_event(StochasticEventKind::LamellibrachiaRootUptake);
                                }
                                if ui.small_button("Red Crabs").clicked() {
                                    self.world.trigger_event(StochasticEventKind::RedCrabMusselPatrol);
                                }
                            } else if is_rift {
                                if ui.small_button("DVM Ascent").clicked() {
                                    self.world.trigger_event(StochasticEventKind::DielVerticalMigrationSurge);
                                }
                                if ui.small_button("Marine Snow").clicked() {
                                    self.world.trigger_event(StochasticEventKind::MarineSnowMucusFall);
                                }
                                if ui.small_button("Vampire Glow").clicked() {
                                    self.world.trigger_event(StochasticEventKind::VampyroteuthisMucusCloud);
                                }
                                if ui.small_button("Barreleye").clicked() {
                                    self.world.trigger_event(StochasticEventKind::BarreleyeDomeTargetLock);
                                }
                                if ui.small_button("Whale Sonar").clicked() {
                                    self.world.trigger_event(StochasticEventKind::SpermWhaleSonarDive);
                                }
                                if ui.small_button("Giant Squid").clicked() {
                                    self.world.trigger_event(StochasticEventKind::ArchiteuthisJetEncounter);
                                }
                            } else if is_pnw {
                                if ui.small_button("Coho Leap").clicked() {
                                    self.world.trigger_event(StochasticEventKind::CohoSalmonReddLeap);
                                }
                                if ui.small_button("15N Hyphae").clicked() {
                                    self.world.trigger_event(StochasticEventKind::MycorrhizalNitrogenPulse);
                                }
                                if ui.small_button("Dipper Walk").clicked() {
                                    self.world.trigger_event(StochasticEventKind::DipperUnderwaterWalk);
                                }
                                if ui.small_button("Banana Slug").clicked() {
                                    self.world.trigger_event(StochasticEventKind::BananaSlugSporeTrail);
                                }
                                if ui.small_button("Spotted Owl").clicked() {
                                    self.world.trigger_event(StochasticEventKind::SpottedOwlDuskGlide);
                                }
                                if ui.small_button("Mist Drizzle").clicked() {
                                    self.world.trigger_event(StochasticEventKind::PacificDrizzleSunbeam);
                                }
                            } else if is_vent {
                                if ui.small_button("360 degC Surge").clicked() {
                                    self.world.trigger_event(StochasticEventKind::BlackSmokerSuperPlume);
                                }
                                if ui.small_button("Ghost Shark").clicked() {
                                    self.world.trigger_event(StochasticEventKind::GhostSharkAbyssalGlide);
                                }
                                if ui.small_button("Atolla Alarm").clicked() {
                                    self.world.trigger_event(StochasticEventKind::AtollaBiolumBurglarAlarm);
                                }
                                if ui.small_button("Yeti Dance").clicked() {
                                    self.world.trigger_event(StochasticEventKind::YetiCrabBacterialDance);
                                }
                                if ui.small_button("Vent Octopus").clicked() {
                                    self.world.trigger_event(StochasticEventKind::VulcanoctopusTubewormHunt);
                                }
                                if ui.small_button("Sulfide Crack").clicked() {
                                    self.world.trigger_event(StochasticEventKind::SulfideFissureFlocRelease);
                                }
                            } else if is_lake {
                                if ui.small_button("Osprey Dive").clicked() {
                                    self.world.trigger_event(StochasticEventKind::OspreyPlungeDive);
                                }
                                if ui.small_button("Loon Dive").clicked() {
                                    self.world.trigger_event(StochasticEventKind::CommonLoonSubmergeDive);
                                }
                                if ui.small_button("Mayfly Rise").clicked() {
                                    self.world.trigger_event(StochasticEventKind::MayflySurfaceHatch);
                                }
                                if ui.small_button("Mallard Dabble").clicked() {
                                    self.world.trigger_event(StochasticEventKind::MallardDabbleRipple);
                                }
                                if ui.small_button("Crayfish Plume").clicked() {
                                    self.world.trigger_event(StochasticEventKind::CrayfishLeafPackPlume);
                                }
                                if ui.small_button("Loon & Fireflies").clicked() {
                                    self.world.trigger_event(StochasticEventKind::FireflyLoonNocturne);
                                }
                            } else if is_coral {
                                if ui.small_button("Tidal Flush").clicked() {
                                    self.world.trigger_event(StochasticEventKind::LagoonTidalFlush);
                                }
                                if ui.small_button("Parrotfish Sand").clicked() {
                                    self.world.trigger_event(StochasticEventKind::ParrotfishSandCloud);
                                }
                                if ui.small_button("Hermit Plume").clicked() {
                                    self.world.trigger_event(StochasticEventKind::HermitCrabMucusPlume);
                                }
                                if ui.small_button("Turtle Breath").clicked() {
                                    self.world.trigger_event(StochasticEventKind::SeaTurtleSurfaceBreath);
                                }
                                if ui.small_button("Shark Pass").clicked() {
                                    self.world.trigger_event(StochasticEventKind::BlacktipSharkPass);
                                }
                                if ui.small_button("Coral GFP").clicked() {
                                    self.world.trigger_event(StochasticEventKind::CoralGfpBiofluorescence);
                                }
                            } else if is_kelp {
                                if ui.small_button("Upwelling").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::CoastalUpwellingPulse);
                                }
                                if ui.small_button("Drift Kelp").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::DriftKelpDetachment);
                                }
                                if ui.small_button("Crab Plume").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::CrabScentPlumeWave);
                                }
                                if ui.small_button("Otter Dive").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::SeaOtterUrchinDive);
                                }
                                if ui.small_button("Seal Glide").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::HarborSealKelpGlide);
                                }
                                if ui.small_button("Octopus Jet").clicked() {
                                    self.world.trigger_event(
                                        StochasticEventKind::OctopusChromatophoreShift,
                                    );
                                }
                                if ui.small_button("Plankton Glow").clicked() {
                                    self.world.trigger_event(
                                        StochasticEventKind::DinoflagellateBiolumSwirl,
                                    );
                                }
                            } else {
                                if ui.small_button("Rain Squall").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::TropicalSunshower);
                                }
                                if ui.small_button("Fruit Drop").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::CanopyFruitMastDrop);
                                }
                                if ui.small_button("Ant Trail").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::AntTrailForagingWave);
                                }
                                if ui.small_button("Monkey Swing").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::MonkeyCanopyTransit);
                                }
                                if ui.small_button("Panther Stalk").clicked() {
                                    self.world
                                        .trigger_event(StochasticEventKind::PantherUnderbrushProwl);
                                }
                                if ui.small_button("Boa Sense").clicked() {
                                    self.world.trigger_event(StochasticEventKind::BoaAmbushAlert);
                                }
                                if ui.small_button("Mycena Glow").clicked() {
                                    self.world.trigger_event(
                                        StochasticEventKind::BioluminescentSporePulse,
                                    );
                                }
                            }
                        });

                        ui.separator();
                        ui.heading("Keystone Cascade & Sparkline");
                        ui.small(format!("Keystone: {}", self.world.biome.keystone_guild_label()));
                        let spark_series: [(usize, &str, &str, Color32); 4] = [
                            (1, "L1 Producers", "L1 Producers", Color32::from_rgb(74, 222, 128)),
                            (2, "L2 Primary", "L2 Primary Consumers", Color32::from_rgb(56, 189, 248)),
                            (3, "L3 Meso", "L3 Mesopredators", Color32::from_rgb(250, 190, 64)),
                            (4, "L4 Apex", "L4 Apex Predators", Color32::from_rgb(251, 113, 133)),
                        ];
                        ui.horizontal_wrapped(|ui| {
                            for &(_, short_lbl, _, col) in &spark_series {
                                ui.small(RichText::new(format!("● {short_lbl}")).color(col));
                            }
                        });
                        let (spark_rect, spark_resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 92.0),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            spark_rect,
                            egui::CornerRadius::same(6),
                            Color32::from_rgb(8, 22, 20),
                        );
                        let plot_rect = egui::Rect::from_min_max(
                            egui::pos2(spark_rect.left() + 34.0, spark_rect.top() + 6.0),
                            egui::pos2(spark_rect.right() - 6.0, spark_rect.bottom() - 16.0),
                        );
                        let max_pct = 230.0_f32;
                        let pct_to_y = |pct: f32| -> f32 {
                            let ratio = (pct / max_pct).clamp(0.0, 1.0);
                            plot_rect.bottom() - ratio * plot_rect.height()
                        };

                        // Y-axis % ticks and horizontal reference lines (0%, 100% baseline, 200%)
                        let tick_font = egui::FontId::monospace(9.5);
                        let tick_col = Color32::from_rgb(148, 163, 184);
                        for &(pct_val, label) in &[(200.0_f32, "200%"), (100.0_f32, "100%"), (0.0_f32, "0%")] {
                            let y = pct_to_y(pct_val);
                            ui.painter().text(
                                egui::pos2(plot_rect.left() - 4.0, y),
                                egui::Align2::RIGHT_CENTER,
                                label,
                                tick_font.clone(),
                                if (pct_val - 100.0).abs() < 1.0 {
                                    Color32::from_rgb(203, 213, 225)
                                } else {
                                    tick_col
                                },
                            );
                            if (pct_val - 100.0).abs() < 1.0 {
                                let dash = 5.0_f32;
                                let gap = 4.0_f32;
                                let mut x = plot_rect.left();
                                let base_stroke = egui::Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(203, 213, 225, 130),
                                );
                                while x < plot_rect.right() {
                                    let x_end = (x + dash).min(plot_rect.right());
                                    ui.painter().line_segment(
                                        [egui::pos2(x, y), egui::pos2(x_end, y)],
                                        base_stroke,
                                    );
                                    x += dash + gap;
                                }
                            } else {
                                ui.painter().line_segment(
                                    [egui::pos2(plot_rect.left(), y), egui::pos2(plot_rect.right(), y)],
                                    egui::Stroke::new(
                                        0.7_f32,
                                        Color32::from_rgba_unmultiplied(100, 116, 139, 55),
                                    ),
                                );
                            }
                        }

                        // X-axis time ticks (-span, -span/2, Now)
                        let hist = &self.world.ledger.biomass_history;
                        let span_sec = if hist.len() >= 2 {
                            (hist.len() - 1) as f32 * 0.35
                        } else {
                            22.0
                        };
                        for (frac, align, label) in [
                            (0.0_f32, egui::Align2::LEFT_TOP, format!("-{:.0}s", span_sec)),
                            (0.5_f32, egui::Align2::CENTER_TOP, format!("-{:.0}s", span_sec * 0.5)),
                            (1.0_f32, egui::Align2::RIGHT_TOP, "Now".to_string()),
                        ] {
                            let tx = plot_rect.left() + frac * plot_rect.width();
                            ui.painter().line_segment(
                                [
                                    egui::pos2(tx, plot_rect.bottom()),
                                    egui::pos2(tx, plot_rect.bottom() + 3.0),
                                ],
                                egui::Stroke::new(0.8_f32, tick_col),
                            );
                            ui.painter().text(
                                egui::pos2(tx, plot_rect.bottom() + 4.0),
                                align,
                                label,
                                tick_font.clone(),
                                tick_col,
                            );
                        }

                        let baselines = TrophicEnergyLedger::baseline_for_biome(self.world.biome);
                        if hist.len() >= 2 {
                            for &(series_idx, _, _, col) in &spark_series {
                                let base_v = baselines[series_idx].max(1.0);
                                let pts: Vec<egui::Pos2> = hist
                                    .iter()
                                    .enumerate()
                                    .map(|(i, sample)| {
                                        let x = plot_rect.left()
                                            + (i as f32 / (hist.len() - 1) as f32)
                                                * plot_rect.width();
                                        let pct = (sample[series_idx] / base_v) * 100.0;
                                        egui::pos2(x, pct_to_y(pct))
                                    })
                                    .collect();
                                ui.painter()
                                    .add(egui::Shape::line(pts, egui::Stroke::new(1.6_f32, col)));
                            }
                        }
                        let hover_idx = if hist.len() >= 2 {
                            spark_resp.hover_pos().map(|hp| {
                                let t = ((hp.x - plot_rect.left()) / plot_rect.width().max(1.0))
                                    .clamp(0.0, 1.0);
                                ((t * (hist.len() - 1) as f32).round() as usize)
                                    .min(hist.len() - 1)
                            })
                        } else {
                            None
                        };
                        if let Some(hi) = hover_idx {
                            let hx = plot_rect.left()
                                + (hi as f32 / (hist.len() - 1) as f32) * plot_rect.width();
                            ui.painter().line_segment(
                                [
                                    egui::pos2(hx, plot_rect.top()),
                                    egui::pos2(hx, plot_rect.bottom()),
                                ],
                                egui::Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(226, 232, 240, 150),
                                ),
                            );
                        }
                        let live_kcal = self.world.ledger.biomass_kcal;
                        let hovered_sample = hover_idx.and_then(|i| hist.get(i).copied());
                        spark_resp.on_hover_ui_at_pointer(|ui| {
                            ui.strong("Keystone Biomass Cascade (Live & Sampled)");
                            let sample = hovered_sample.unwrap_or(live_kcal);
                            for &(idx, _, lbl, col) in &spark_series {
                                let base = baselines[idx].max(1.0);
                                let live_v = live_kcal[idx];
                                let live_pct = (live_v / base) * 100.0;
                                if hovered_sample.is_some() {
                                    let samp_v = sample[idx];
                                    let samp_pct = (samp_v / base) * 100.0;
                                    ui.colored_label(
                                        col,
                                        format!(
                                            "{lbl}: {live_v:.0} kcal ({live_pct:.0}% of baseline) | sample: {samp_v:.0} kcal ({samp_pct:.0}%)"
                                        ),
                                    );
                                } else {
                                    ui.colored_label(
                                        col,
                                        format!(
                                            "{lbl}: {live_v:.0} kcal ({live_pct:.0}% of baseline)"
                                        ),
                                    );
                                }
                            }
                        });

                        ui.separator();
                        ui.heading("Trophic Energy Pyramid")
                            .on_hover_text("Standing biomass (kcal) & Lindeman production transfer efficiency (L1: NPP/GPP, L2-L4: P_n / P_{n-1}, L0: microbial CUE).");
                        for stratum in TrophicStratum::ALL.into_iter().rev() {
                            let kcal = self.world.ledger.biomass_kcal[stratum.index()];
                            let eff = self.world.ledger.transfer_efficiency_pct(stratum);
                            let [r, g, b] = stratum.badge_rgb();
                            ui.colored_label(
                                Color32::from_rgb(r, g, b),
                                format!("{}: {:.0} kcal ({:.1}%)", stratum.short_label(), kcal, eff),
                            );
                        }
                        let phero = self.world.floor_field.total_active_pheromone();
                        let active_items: u32 = self
                            .world
                            .ant_patches
                            .iter()
                            .map(|p| p.remaining_fragments)
                            .sum();
                        if is_tidepool {
                            ui.small(format!(
                                "Kelp Wrack Scent: {:.1} u (Fragments: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Intertidal Wrack: {:.1} g | Upwelled DIN: {:.1} mg",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        } else if is_brine {
                            ui.small(format!(
                                "Dissolved CH4 Plume: {:.1} u (Clathrate bits: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Seep Carbon Pool: {:.1} g | CH4/H2S Flux: {:.1} mM",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        } else if is_rift {
                            ui.small(format!(
                                "Marine Snow Eddy: {:.1} u (Mucus houses: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Phytodetritus Flux: {:.1} g | Upwelled NO3/PO4: {:.1} mg",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        } else if is_pnw {
                            ui.small(format!(
                                "Slug Spore Mucus: {:.1} u (Chanterelle bits: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Nurse-Log Humus: {:.1} g | Mycorrhizal 15N: {:.1} mg",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        } else if is_vent {
                            ui.small(format!(
                                "H2S Sulfide Plume: {:.1} u (Floc bits: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Chemosynthetic Floc: {:.1} g | H2S/CH4/Fe2+: {:.1} mM",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        } else if is_lake {
                            ui.small(format!(
                                "Leaf-Pack Plume: {:.1} u (Alder bits: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Lakebed Detritus: {:.1} g | Dissolved N/P: {:.1} mg",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        } else if is_coral {
                            ui.small(format!(
                                "Coral Mucus Plume: {:.1} u (Mucus bits: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Carbonate Detritus: {:.1} g | Lagoon DIN/DIP: {:.1} mg",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        } else if is_kelp {
                            ui.small(format!(
                                "Benthic Scent Plume: {:.1} u (Drift bits: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Marine Detritus: {:.1} g | Upwelled NO3/PO4: {:.1} mg",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        } else {
                            ui.small(format!(
                                "Ant Trail Pheromone: {:.1} u (Patch leaves: {})",
                                phero, active_items
                            ));
                            ui.small(format!(
                                "Soil Detritus: {:.1} g | Mineral N/P: {:.1} mg",
                                self.world.ledger.detritus_pool_g,
                                self.world.ledger.mineral_nutrient_pool_mg
                            ));
                        }

                        ui.separator();
                        ui.heading("Selected Organism");
                        if let Some(sel_id) = self.selected_organism_id {
                            if let Some(org) = self.world.organisms.iter().find(|o| o.id == sel_id)
                            {
                                ui.strong(org.species.common_name());
                                ui.label(RichText::new(org.species.scientific_name()).italics());
                                ui.label(format!("Stratum: {}", org.stratum().short_label()));
                                ui.label(format!("Behavior: {}", org.state.description()));
                                ui.label(format!("Velocity: {:.2} m/s", org.speed_m_s()));
                                ui.label(format!(
                                    "Energy Reserve: {:.1} / {:.1} kcal",
                                    org.energy_kcal, org.max_energy_kcal
                                ));
                            }
                        } else {
                            ui.weak("Click any organism in the 3D viewport to inspect its live ethology.");
                        }

                        ui.separator();
                        ui.heading("Field Observation Log");
                        egui::ScrollArea::vertical()
                            .max_height(150.0)
                            .show(ui, |ui| {
                                for entry in self.world.events.log.iter().rev().take(12) {
                                    ui.small(
                                        RichText::new(format!(
                                            "[{}] {}",
                                            entry.formatted_clock(),
                                            entry.title
                                        ))
                                        .strong(),
                                    );
                                    ui.small(&entry.detail);
                                    ui.add_space(4.0);
                                }
                            });

                        ui.separator();
                        ui.heading("Storage, Export & Snapshots");
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("Export Snapshot (.json)").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Trophic Snapshot JSON", &["json"])
                                    .set_file_name(format!("{}.trophic.json", self.slot_name_input))
                                    .save_file()
                                {
                                    let snap = TrophicSnapshotV1::from_world(
                                        &self.slot_name_input,
                                        self.world.clone(),
                                    );
                                    match serde_json::to_string_pretty(&snap)
                                        .map_err(|e| format!("JSON serialize error: {e}"))
                                        .and_then(|json| {
                                            std::fs::write(&path, json)
                                                .map_err(|e| format!("Write failed: {e}"))
                                        }) {
                                        Ok(()) => {
                                            self.status_banner =
                                                format!("Exported snapshot to {}", path.display());
                                        }
                                        Err(e) => self.status_banner = e,
                                    }
                                }
                            }
                            if ui.small_button("Import Snapshot (.json)").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Trophic Snapshot JSON", &["json"])
                                    .pick_file()
                                {
                                    match std::fs::read_to_string(&path)
                                        .map_err(|e| format!("Read failed: {e}"))
                                        .and_then(|txt| {
                                            serde_json::from_str::<TrophicSnapshotV1>(&txt)
                                                .map_err(|e| format!("Invalid snapshot JSON: {e}"))
                                        }) {
                                        Ok(snap) => {
                                            self.world = snap.world;
                                            self.selected_organism_id = None;
                                            self.camera.snap_to_preset(CameraPreset::SideDiorama);
                                            self.status_banner =
                                                format!("Imported snapshot '{}'", snap.slot_name);
                                        }
                                        Err(e) => self.status_banner = e,
                                    }
                                }
                            }
                            if ui.small_button("Export Soundscape (.wav)").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Stereo WAV Audio", &["wav"])
                                    .set_file_name("trophic_soundscape.wav")
                                    .save_file()
                                {
                                    match export_ambient_soundscape_wav(&path, 12.0) {
                                        Ok(()) => {
                                            self.status_banner =
                                                format!("Exported WAV to {}", path.display());
                                        }
                                        Err(e) => {
                                            self.status_banner = format!("WAV export error: {e}");
                                        }
                                    }
                                }
                            }
                            if ui
                                .small_button("Cascade Sweep (JSON+CSV)")
                                .on_hover_text("Run baseline vs. keystone-removed vs. apex/herbivore perturbation sensitivity sweep across all 9 biomes")
                                .clicked()
                            {
                                self.export_cascade_sweep(false);
                            }
                            if ui
                                .small_button("Stability & Reactivity")
                                .on_hover_text("Inspect 6x6 ODE Jacobian eigenvalues, May complexity, and Neubert-Caswell reactivity across all 9 biomes")
                                .clicked()
                            {
                                self.open_stability_audit();
                            }
                            if ui
                                .small_button("Enrichment & Q10 Sweep")
                                .on_hover_text("Run Paradox of Enrichment (0.6x-2.8x GPP) & Q10 warming bifurcation sweep")
                                .clicked()
                            {
                                self.open_enrichment_sweep();
                            }
                            if ui.small_button("Open SQLite DB (.sqlite3)").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("SQLite Database", &["sqlite3", "sqlite", "db"])
                                    .pick_file()
                                {
                                    match PersistenceStore::open(&path) {
                                        Ok(new_store) => {
                                            self.slots_cache =
                                                new_store.list_slots().unwrap_or_default();
                                            self.store = Some(new_store);
                                            self.status_banner =
                                                format!("Opened SQLite DB {}", path.display());
                                        }
                                        Err(e) => {
                                            self.status_banner =
                                                format!("SQLite open error: {e}");
                                        }
                                    }
                                }
                            }
                        });

                        if self.store.is_some() {
                            ui.add_space(4.0);
                            ui.label(RichText::new("SQLite WAL Snapshots").strong());
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.slot_name_input)
                                        .id(egui::Id::new("slot_name_input")),
                                );
                                if ui.button("Save").clicked() {
                                    if let Some(ref st) = self.store {
                                        match st.save_world(&self.slot_name_input, &self.world) {
                                            Ok(()) => {
                                                self.status_banner =
                                                    format!("Saved '{}'", self.slot_name_input);
                                                self.slots_cache =
                                                    st.list_slots().unwrap_or_default();
                                            }
                                            Err(e) => self.status_banner = e,
                                        }
                                    }
                                }
                            });
                            let mut load_target = None;
                            for slot in &self.slots_cache {
                                if ui
                                    .small_button(format!(
                                        "Load {} ({}, Day {})",
                                        slot.slot_name, slot.biome_name, slot.day_count
                                    ))
                                    .clicked()
                                {
                                    load_target = Some(slot.slot_name.clone());
                                }
                            }
                            if let (Some(name), Some(ref st)) = (load_target, &self.store) {
                                match st.load_world(&name) {
                                    Ok(w) => {
                                        if self.world.biome != w.biome {
                                            self.camera.snap_to_preset(CameraPreset::SideDiorama);
                                        }
                                        self.world = w;
                                        self.selected_organism_id = None;
                                        self.status_banner = format!("Restored '{}'", name);
                                    }
                                    Err(e) => {
                                        self.status_banner = format!("Failed loading '{name}': {e}");
                                    }
                                }
                            }
                        }
                        if !self.status_banner.is_empty() {
                            ui.small(&self.status_banner);
                        }
                    });
            }
        }

        egui::TopBottomPanel::bottom("hearth_bottom_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.small("Copyright CRV Science Network  |  GPL-3.0-or-later  |  TrophicHearth v0.9.3");
                ui.separator();
                if ui.small_button("Controls & About (F1)").clicked() {
                    self.show_about_window = !self.show_about_window;
                }
                ui.hyperlink_to("crvscience.com", "https://crvscience.com");
                if !self.status_banner.is_empty() {
                    ui.separator();
                    ui.weak(&self.status_banner);
                }
            });
        });

        if self.show_about_window {
            let mut open = self.show_about_window;
            let mut jump_biome: Option<BiomeKind> = None;
            egui::Window::new("TrophicHearth — Controls, Biomes & About (F1)")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(680.0)
                .max_height(560.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.heading("TrophicHearth v0.9.3");
                        ui.label("Copyright CRV Science Network  |  License: GNU General Public License v3.0 or later (GPL-3.0-or-later)");
                        ui.small(
                            "Nine-biome 3D living trophic diorama, coupled Lotka-Volterra / Rosenzweig-MacArthur ODE observatory, diurnal atmosphere, and stereo bioacoustic soundscape workstation.",
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to("CRV Science Network", "https://crvscience.com");
                            ui.separator();
                            ui.hyperlink_to("CRV Science Public Apps", "https://crvscience.com/apps");
                        });

                        ui.separator();
                        ui.heading("Interactive Controls & Hotkeys");
                        egui::Grid::new("f1_controls_grid")
                            .striped(true)
                            .spacing([14.0, 4.0])
                            .show(ui, |ui| {
                                ui.strong("Shortcut / Input");
                                ui.strong("Action");
                                ui.end_row();
                                for (key, desc) in [
                                    ("1 / 2 / 3 / 4", "Smoothly glide between the 4 camera presets (Side Diorama, Macro, Canopy/Apex, Substrate)"),
                                    ("0", "Reset Trophic Lens to All Strata"),
                                    ("Shift + 0..4", "Focus single trophic stratum (L0 Decomposers .. L4 Apex Predators)"),
                                    ("[  /  ]", "Cycle previous / next biome across all 9 ecosystems"),
                                    ("K", "Toggle keystone guild removal (Paine 1966 / Estes-Palmisano trophic cascade)"),
                                    ("Ctrl + K", "Open fuzzy Command Palette for biomes, strata, cameras, stability & enrichment sweeps"),
                                    ("F", "Toggle calm 3D food-web energy-flux arcs (L0 -> L1 -> L2 -> L3 -> L4)"),
                                    ("Space", "Pause / resume simulation"),
                                    ("Tab", "Toggle borderless Zen Hearth Mode"),
                                    ("M", "Mute / unmute procedural bioacoustic audio"),
                                    ("F1", "Toggle this Controls & Biome Reference panel"),
                                    ("Esc", "Cascade: Close panel -> Exit Hearth Mode -> Deselect organism"),
                                    ("Left-Drag / Right-Drag", "FreeOrbit camera yaw/pitch / pan target"),
                                    ("Scroll Wheel (Viewport)", "Zoom camera distance (4.5 m - 32.0 m, guarded by viewport hover)"),
                                    ("Click Organism", "Inspect species, behavior state, velocity, and kcal reserve"),
                                ] {
                                    ui.monospace(key);
                                    ui.label(desc);
                                    ui.end_row();
                                }
                            });

                        ui.separator();
                        ui.heading("Nine-Biome Ecological Reference");
                        let mut grid_biomes = egui::Grid::new("f1_biomes_grid")
                            .striped(true)
                            .spacing([12.0, 5.0]);
                        grid_biomes = grid_biomes.num_columns(4);
                        grid_biomes.show(ui, |ui| {
                            ui.strong("Biome");
                            ui.strong("Unit");
                            ui.strong("Keystone Guild");
                            ui.strong("Jump");
                            ui.end_row();
                            for biome in BiomeKind::ALL {
                                ui.label(biome.title())
                                    .on_hover_text(biome.hover_tooltip());
                                ui.monospace(biome.telemetry_unit().trim());
                                ui.small(biome.keystone_guild_label());
                                let active = self.world.biome == biome;
                                if ui.selectable_label(active, if active { "Active" } else { "Load" }).clicked() {
                                    jump_biome = Some(biome);
                                }
                                ui.end_row();
                            }
                        });

                        ui.add_space(8.0);
                        if ui.button("Close (Esc / F1)").clicked() {
                            self.show_about_window = false;
                        }
                    });
                });
            if let Some(b) = jump_biome {
                self.switch_biome(b);
            }
            if !open {
                self.show_about_window = false;
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                let resp = ui.allocate_rect(
                    rect,
                    Sense::click_and_drag() - Sense::focusable_noninteractive(),
                );

                if resp.dragged_by(egui::PointerButton::Primary) {
                    let delta = resp.drag_delta();
                    self.camera.preset = CameraPreset::FreeOrbit;
                    self.camera.cancel_interpolation();
                    self.camera.yaw_rad =
                        (self.camera.yaw_rad - delta.x * 0.005).clamp(-0.95, 0.95);
                    self.camera.pitch_rad =
                        (self.camera.pitch_rad + delta.y * 0.004).clamp(-0.22, 0.65);
                }
                if resp.dragged_by(egui::PointerButton::Secondary) {
                    let delta = resp.drag_delta();
                    self.camera.preset = CameraPreset::FreeOrbit;
                    self.camera.cancel_interpolation();
                    self.camera.target.x =
                        (self.camera.target.x - delta.x * 0.025).clamp(-10.0, 10.0);
                    self.camera.target.y =
                        (self.camera.target.y + delta.y * 0.025).clamp(-0.5, 13.5);
                }
                if resp.hovered() {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 0.1 {
                        self.camera.zoom_by(-scroll * 0.025);
                    }
                }

                let painter = ui.painter_at(rect);
                let hitboxes = render_rainforest_viewport(
                    &painter,
                    rect,
                    &self.world,
                    &self.camera,
                    self.selected_organism_id,
                );

                let find_nearest_organism = |pos: egui::Pos2| -> Option<u32> {
                    let mut best: Option<(u32, f32)> = None;
                    for &(oid, sp) in &hitboxes {
                        let d = sp.distance(pos);
                        if d < 26.0 && best.map_or(true, |(_, bd)| d < bd) {
                            best = Some((oid, d));
                        }
                    }
                    best.map(|(id, _)| id)
                };

                if resp.clicked() {
                    if let Some(click_pos) = resp.interact_pointer_pos() {
                        self.selected_organism_id = find_nearest_organism(click_pos);
                    }
                }

                let zen_pill = egui::Rect::from_min_size(
                    rect.right_top() + egui::vec2(-165.0, 12.0),
                    egui::vec2(152.0, 26.0),
                );
                if let Some(hover_pos) = resp.hover_pos() {
                    if !(self.zen_hearth_mode && zen_pill.contains(hover_pos)) {
                        if let Some(hovered_id) = find_nearest_organism(hover_pos) {
                            if let Some(org) =
                                self.world.organisms.iter().find(|o| o.id == hovered_id)
                            {
                                resp.clone().on_hover_text(format!(
                                    "{} ({})\n{} • {:.1} kcal",
                                    org.species.common_name(),
                                    org.species.scientific_name(),
                                    org.stratum().short_label(),
                                    org.energy_kcal,
                                ));
                            }
                        }
                    }
                }

                if self.zen_hearth_mode {
                    painter.rect_filled(
                        zen_pill,
                        13.0,
                        Color32::from_rgba_unmultiplied(12, 22, 24, 155),
                    );
                    painter.text(
                        zen_pill.center(),
                        egui::Align2::CENTER_CENTER,
                        "Hearth Mode (Tab)",
                        egui::FontId::proportional(12.0),
                        Color32::from_rgb(185, 238, 225),
                    );
                    if resp.clicked() {
                        if let Some(p) = resp.interact_pointer_pos() {
                            if zen_pill.contains(p) {
                                self.zen_hearth_mode = false;
                            }
                        }
                    }
                }
            });

        if tab_toggled_hearth {
            if let Some(fid) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(fid));
            }
        }

        if self.show_command_palette {
            let filtered = self.filtered_palette_commands();
            if !filtered.is_empty() {
                self.command_palette_selected = self.command_palette_selected.min(filtered.len() - 1);
            } else {
                self.command_palette_selected = 0;
            }
            let (up_pressed, down_pressed, enter_pressed) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::Enter),
                )
            });
            if up_pressed && !filtered.is_empty() {
                self.command_palette_selected = if self.command_palette_selected == 0 {
                    filtered.len() - 1
                } else {
                    self.command_palette_selected - 1
                };
            }
            if down_pressed && !filtered.is_empty() {
                self.command_palette_selected = (self.command_palette_selected + 1) % filtered.len();
            }
            let mut exec_act: Option<TrophicPaletteAction> = if enter_pressed {
                filtered.get(self.command_palette_selected).map(|(_, _, a)| *a)
            } else {
                None
            };
            let mut open = self.show_command_palette;
            egui::Window::new("Command Palette (Ctrl+K)")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, egui::Vec2::new(0.0, 56.0))
                .default_width(540.0)
                .show(ctx, |ui| {
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.command_palette_query)
                            .id(egui::Id::new("trophic_cmd_palette_input"))
                            .desired_width(f32::INFINITY)
                            .hint_text("Filter biomes, trophic strata, cameras, or cascade sensitivity sweeps..."),
                    );
                    if self.palette_focus_pending {
                        edit.request_focus();
                        self.palette_focus_pending = false;
                    }
                    if edit.changed() {
                        self.command_palette_selected = 0;
                    }
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(270.0).show(ui, |ui| {
                        if filtered.is_empty() {
                            ui.small("No matching commands.");
                        } else {
                            for (idx, (label, group, act)) in filtered.iter().enumerate() {
                                let selected = idx == self.command_palette_selected;
                                if ui
                                    .selectable_label(selected, format!("[{group}] {label}"))
                                    .clicked()
                                {
                                    exec_act = Some(*act);
                                }
                            }
                        }
                    });
                    ui.separator();
                    ui.small("Up/Down: Navigate  |  Enter: Execute  |  Esc: Close");
                });
            if !open {
                self.show_command_palette = false;
            }
            if let Some(act) = exec_act {
                self.show_command_palette = false;
                self.execute_palette_action(act);
            }
        }

        if self.show_stability_modal {
            let mut open = self.show_stability_modal;
            let mut export_all = false;
            let mut export_active = false;
            egui::Window::new("6x6 Jacobian Stability & Neubert–Caswell Reactivity Audit")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(780.0)
                .max_height(520.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    if let Some(ref rep) = self.last_stability_report {
                        ui.label(
                            RichText::new(format!(
                                "Mean Reactivity: Intact {:+.4} s⁻¹ vs Keystone-Removed {:+.4} s⁻¹  |  Asymptotically Stable Regimes: {}/{}  |  Reactive: {}/{}",
                                rep.mean_reactivity_intact_s,
                                rep.mean_reactivity_keystone_s,
                                rep.stable_regimes_count,
                                rep.rows.len(),
                                rep.reactive_regimes_count,
                                rep.rows.len()
                            ))
                            .strong(),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("Export All 9 Biomes (JSON+CSV)").clicked() {
                                export_all = true;
                            }
                            if ui.small_button("Export Active Biome (JSON+CSV)").clicked() {
                                export_active = true;
                            }
                        });
                        ui.separator();
                        egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                            egui::Grid::new("stability_audit_grid")
                                .striped(true)
                                .spacing([10.0, 4.0])
                                .show(ui, |ui| {
                                    ui.strong("Biome");
                                    ui.strong("Regime");
                                    ui.strong("Re(λ_max)");
                                    ui.strong("Return (s)");
                                    ui.strong("Reactivity");
                                    ui.strong("May σ√(SC)");
                                    ui.strong("L4/L1");
                                    ui.end_row();
                                    for r in &rep.rows {
                                        let active = r.biome_title == self.world.biome.title();
                                        if active {
                                            ui.label(RichText::new(&r.biome_short).strong().color(Color32::from_rgb(56, 189, 248)));
                                        } else {
                                            ui.label(&r.biome_short);
                                        }
                                        ui.small(&r.regime_label);
                                        ui.monospace(format!("{:+.4}", r.dominant_real_eigenvalue_s));
                                        ui.monospace(
                                            r.return_time_s
                                                .map(|v| format!("{v:.2}"))
                                                .unwrap_or_else(|| "inf".to_string()),
                                        );
                                        ui.monospace(format!("{:+.4}", r.neubert_caswell_reactivity_s));
                                        ui.monospace(format!("{:.4}", r.may_complexity_index));
                                        ui.monospace(format!("{:.4}", r.apex_to_producer_biomass_ratio));
                                        ui.end_row();
                                    }
                                });
                        });
                    } else {
                        ui.weak("Computing stability audit...");
                    }
                });
            if !open {
                self.show_stability_modal = false;
            }
            if export_all {
                self.export_stability_audit(false);
            } else if export_active {
                self.export_stability_audit(true);
            }
        }

        if self.show_enrichment_modal {
            let mut open = self.show_enrichment_modal;
            let mut rerun_sweep = false;
            let mut export_all = false;
            let mut export_active = false;
            egui::Window::new("Paradox of Enrichment (0.6x–2.8x GPP) & Q10 Warming Sweep")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(820.0)
                .max_height(540.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Thermal Offset ΔT (°C):");
                        let sl = ui.add(
                            egui::Slider::new(&mut self.enrichment_delta_temp_c, -2.0..=5.0)
                                .step_by(0.5)
                                .suffix(" °C"),
                        );
                        if sl.changed() {
                            rerun_sweep = true;
                        }
                        if ui.small_button("Re-run 9-Biome Sweep").clicked() {
                            rerun_sweep = true;
                        }
                        if ui.small_button("Export All 9 Biomes (JSON+CSV)").clicked() {
                            export_all = true;
                        }
                        if ui.small_button("Export Active Biome (JSON+CSV)").clicked() {
                            export_active = true;
                        }
                    });
                    if let Some(ref rep) = self.last_enrichment_report {
                        ui.label(
                            RichText::new(format!(
                                "ΔT = {:+.1}°C  |  Mean L2 CV @ 1.0x: {:.2}%  |  Mean Peak L2 CV (Enriched): {:.2}%  |  Rows: {}",
                                rep.delta_temp_c,
                                rep.mean_l2_cv_baseline_pct,
                                rep.mean_l2_cv_max_enriched_pct,
                                rep.rows.len()
                            ))
                            .strong(),
                        );
                        ui.separator();
                        egui::ScrollArea::vertical().max_height(390.0).show(ui, |ui| {
                            egui::Grid::new("enrichment_sweep_grid")
                                .striped(true)
                                .spacing([10.0, 4.0])
                                .show(ui, |ui| {
                                    ui.strong("Biome");
                                    ui.strong("Enrich");
                                    ui.strong("L1 kcal");
                                    ui.strong("L2 kcal");
                                    ui.strong("L4 kcal");
                                    ui.strong("L2 CV %");
                                    ui.strong("Re(λ_max)");
                                    ui.strong("Regime");
                                    ui.end_row();
                                    for r in &rep.rows {
                                        let active = r.biome_title == self.world.biome.title();
                                        if active {
                                            ui.label(
                                                RichText::new(&r.biome_short)
                                                    .strong()
                                                    .color(Color32::from_rgb(56, 189, 248)),
                                            );
                                        } else {
                                            ui.label(&r.biome_short);
                                        }
                                        ui.monospace(format!("{:.1}x", r.enrichment_factor));
                                        ui.monospace(format!("{:.0}", r.final_l1_kcal));
                                        ui.monospace(format!("{:.0}", r.final_l2_kcal));
                                        ui.monospace(format!("{:.1}", r.final_l4_kcal));
                                        ui.monospace(format!("{:.2}%", r.l2_oscillation_cv_pct));
                                        ui.monospace(format!("{:+.4}", r.endpoint_dom_real_eig_s));
                                        ui.small(&r.regime_class);
                                        ui.end_row();
                                    }
                                });
                        });
                    } else {
                        ui.weak("Computing enrichment bifurcation sweep...");
                    }
                });
            if !open {
                self.show_enrichment_modal = false;
            }
            if rerun_sweep {
                self.last_enrichment_report = Some(run_enrichment_bifurcation_sweep(
                    None,
                    self.enrichment_delta_temp_c,
                    20.0,
                    0.05,
                ));
            }
            if export_all {
                self.export_enrichment_sweep(false);
            } else if export_active {
                self.export_enrichment_sweep(true);
            }
        }

        if self.show_ena_modal {
            let mut open = self.show_ena_modal;
            let mut export_all = false;
            let mut export_active = false;
            egui::Window::new("Ulanowicz Ecological Network Analysis (ENA) & Finn Cycling Index")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(840.0)
                .max_height(540.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("Export All 9 Biomes (JSON+CSV)").clicked() {
                            export_all = true;
                        }
                        if ui.small_button("Export Active Biome (JSON+CSV)").clicked() {
                            export_active = true;
                        }
                    });
                    if let Some(ref rep) = self.last_ena_report {
                        ui.label(
                            RichText::new(format!(
                                "Intact Mean A/C: {:.3} (Keystone: {:.3})  |  Mean FCI: {:.3}  |  Robustness: {:.3}  |  Window of Vitality: {}/{}",
                                rep.mean_relative_ascendency_intact,
                                rep.mean_relative_ascendency_keystone,
                                rep.mean_finn_cycling_index_intact,
                                rep.mean_robustness_intact,
                                rep.window_of_vitality_count,
                                rep.rows.len()
                            ))
                            .strong(),
                        );
                        ui.separator();
                        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                            egui::Grid::new("ena_audit_grid")
                                .striped(true)
                                .spacing([10.0, 4.0])
                                .show(ui, |ui| {
                                    ui.strong("Biome");
                                    ui.strong("Regime");
                                    ui.strong("TST");
                                    ui.strong("AMI (bits)");
                                    ui.strong("A/C");
                                    ui.strong("Robust");
                                    ui.strong("FCI");
                                    ui.strong("D:G");
                                    ui.strong("TP_L4");
                                    ui.strong("TE %");
                                    ui.end_row();
                                    for r in &rep.rows {
                                        let active = r.biome_title == self.world.biome.title();
                                        if active {
                                            ui.label(
                                                RichText::new(&r.biome_short)
                                                    .strong()
                                                    .color(Color32::from_rgb(56, 189, 248)),
                                            );
                                        } else {
                                            ui.label(&r.biome_short);
                                        }
                                        ui.small(&r.regime_label);
                                        ui.monospace(format!("{:.1}", r.total_system_throughput));
                                        ui.monospace(format!("{:.3}", r.average_mutual_information_bits));
                                        ui.monospace(format!("{:.3}", r.relative_ascendency_ratio));
                                        ui.monospace(format!("{:.3}", r.ulanowicz_robustness));
                                        ui.monospace(format!("{:.3}", r.finn_cycling_index));
                                        ui.monospace(format!("{:.2}", r.detrital_to_grazing_ratio));
                                        ui.monospace(format!("{:.2}", r.apex_trophic_position));
                                        ui.monospace(format!("{:.1}%", r.mean_lindeman_te_pct));
                                        ui.end_row();
                                    }
                                });
                        });
                    } else {
                        ui.weak("Computing Ecological Network Analysis...");
                    }
                });
            if !open {
                self.show_ena_modal = false;
            }
            if export_all {
                self.export_ena_audit(false);
            } else if export_active {
                self.export_ena_audit(true);
            }
        }
    }
}

impl eframe::App for TrophicHearthApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui_step(ctx, true);
        ctx.request_repaint();
    }
}

struct NoopWaker;

impl std::task::Wake for NoopWaker {
    fn wake(self: std::sync::Arc<Self>) {}
}

fn block_on_future<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = std::task::Waker::from(std::sync::Arc::new(NoopWaker));
    let mut cx = std::task::Context::from_waker(&waker);
    loop {
        match fut.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(val) => return val,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn write_rgba_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(format!(
            "Unexpected RGBA buffer length {} (expected {})",
            rgba.len(),
            expected
        )
        .into());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let file = std::fs::File::create(path)?;
    let writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    encoder.set_filter(png::Filter::Adaptive);
    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(rgba)?;
    png_writer.finish()?;
    Ok(())
}

pub fn render_headless_screenshot(
    out_path: &std::path::Path,
    view: u8,
) -> Result<(), Box<dyn std::error::Error>> {
    use eframe::egui_wgpu::{wgpu, Renderer, ScreenDescriptor};

    let width: u32 = 1600;
    let height: u32 = 1000;
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = block_on_future(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or("No GPU adapter available for offscreen rendering")?;
    let (device, queue) = block_on_future(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("trophic-hearth-offscreen-device"),
            ..Default::default()
        },
        None,
    ))?;

    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("trophic-hearth-offscreen-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bytes_per_row = width * 4;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("trophic-hearth-offscreen-staging"),
        size: (bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut renderer = Renderer::new(&device, format, None, 1, false);
    let egui_ctx = egui::Context::default();
    egui_ctx.set_pixels_per_point(1.0);
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::from_rgb(12, 18, 20);
    visuals.panel_fill = Color32::from_rgb(14, 21, 24);
    egui_ctx.set_visuals(visuals);

    let (biome, hour, cam_preset, trigger_vent_plume) = match view {
        2 => (
            BiomeKind::IndoPacificCoralReef,
            11.5_f32,
            CameraPreset::UnderbrushStalkMacro,
            false,
        ),
        3 => (
            BiomeKind::DeepSeaHydrothermalVent,
            2.0_f32,
            CameraPreset::SideDiorama,
            true,
        ),
        _ => (
            BiomeKind::RockyIntertidalTidepool,
            10.5_f32,
            CameraPreset::SideDiorama,
            false,
        ),
    };

    let mut world = RainforestWorld::new_for_biome(biome, 2026_1116);
    world.diurnal.hour_of_day = hour;
    world.ledger.show_flux_arcs = true;
    if trigger_vent_plume {
        world.trigger_event(StochasticEventKind::BlackSmokerSuperPlume);
    }
    for _ in 0..60 {
        world.step(0.05);
        world.pending_sounds.clear();
    }

    let first_org = world.organisms.first().map(|o| o.id);
    let mut app = TrophicHearthApp::new_headless(world, false);
    app.camera.snap_to_preset(cam_preset);
    if view == 1 {
        app.selected_organism_id = first_org;
    }
    app.show_inspector_drawer = true;

    let warmup_delays_ms = [40u64, 20, 20, 20];
    for (frame_idx, delay_ms) in warmup_delays_ms.into_iter().enumerate() {
        std::thread::sleep(std::time::Duration::from_millis(delay_ms));
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width as f32, height as f32),
            )),
            viewports: std::iter::once((
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(1.0),
                    ..Default::default()
                },
            ))
            .collect(),
            time: Some(frame_idx as f64 / 60.0),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let full_output = egui_ctx.run(raw_input, |ctx| {
            app.ui_step(ctx, false);
        });
        for (id, image_delta) in &full_output.textures_delta.set {
            renderer.update_texture(&device, &queue, *id, image_delta);
        }
        let paint_jobs = egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        let screen_descriptor = ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point: 1.0,
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("trophic-hearth-offscreen-encoder"),
        });
        let user_cmd_bufs = renderer.update_buffers(
            &device,
            &queue,
            &mut encoder,
            &paint_jobs,
            &screen_descriptor,
        );
        {
            let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("trophic-hearth-offscreen-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &texture_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            let mut render_pass = render_pass.forget_lifetime();
            renderer.render(&mut render_pass, &paint_jobs, &screen_descriptor);
        }
        if frame_idx == 3 {
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(bytes_per_row),
                        rows_per_image: Some(height),
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
        queue.submit(user_cmd_bufs.into_iter().chain(std::iter::once(encoder.finish())));
        device.poll(wgpu::Maintain::Wait);
        for id in &full_output.textures_delta.free {
            renderer.free_texture(id);
        }
    }

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv()??;
    let mapped = slice.get_mapped_range();
    write_rgba_png(out_path, width, height, &mapped)?;
    drop(mapped);
    staging.unmap();
    Ok(())
}
