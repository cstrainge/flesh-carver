//! Does what a button, a dial or a command asks for.

use flesh_creature::Clay;

use super::{opening::Source, *};

impl App {
    pub fn act(&mut self, action: Action) {
        self.under_pointer.set(None);
        if self.waits_for_plugin(Some(&action)) {
            return;
        }
        if self.animate.is_on && !keeps_stage(&action) {
            // It all works on the creature in its own pose.
            self.stop_playing();
        }
        let had = self.studio.layer_name();
        self.do_action(action);
        self.back_on_stage();
        if self.studio.layer_name() != had {
            self.keep_layer();
        }
    }

    pub(super) fn do_action(&mut self, action: Action) {
        match action {
            Action::Animate(on) => self.set_animating(on),
            Action::PickMove(_)
            | Action::NewMove
            | Action::NameMove(_)
            | Action::DeleteMove
            | Action::LoopMove(_)
            | Action::MoveLength(_)
            | Action::GoToFrame(_)
            | Action::GoToKey { .. }
            | Action::SetKey
            | Action::Blink
            | Action::ShowWeight(_)
            | Action::TakeWeight
            | Action::DeleteKey(_)
            | Action::SlideKey { .. } => self.act_on_move(action),
            Action::PickPlug(id) => self.pick_plug(id),
            Action::TurnPlugDial(id, name, value) => self.turn_plug_dial(&id, &name, value),
            Action::RunPlug(id) => self.run_plug(id),
            Action::StopPlug => self.stop_plug(),
            Action::Pick(tool) => self.pick(tool),
            Action::Depth(depth) => self.go_down_to(depth),
            // It is there already.
            Action::Choose if self.choices.is_some() => {}
            Action::Choose => {
                self.choices = Some(shelf::creatures());
                self.prefabs = prefabs::all(!self.is_bare);
                self.has_looked = false;
            }
            // Without a creature to go back to, there is still clay to begin with.
            Action::GoBack if self.is_bare => self.bring(Source::New(Clay::Ball), None),
            Action::GoBack => self.close_choices(),
            Action::StopOpening => self.leave_opening(),
            Action::StartFrom(name) => self.put_away(Next::From(name)),
            Action::KeepBody => self.ask_where_to_keep_body(),
            Action::New(clay) => self.put_away(Next::New(clay)),
            Action::Demo => self.put_away(Next::Demo),
            Action::Open(path) => self.put_away(Next::Open(path)),
            Action::Browse => self.browse(),
            Action::Save => self.save(),
            Action::SaveAs => self.ask_where_to_save(),
            Action::AskToExport {
                in_layers,
                for_unreal,
            } => {
                self.order.for_unreal = for_unreal;
                self.order.in_layers = in_layers;
                self.asks_to_export = !self.is_kept_by_slider();
            }
            Action::SetExport(order) => self.order = order,
            Action::Export(does) => {
                self.asks_to_export = false;
                if does {
                    self.ask_where_to_export();
                }
            }
            Action::SendToGame => self.send_to_game(),
            Action::SendElsewhere => self.ask_where_to_send(),
            Action::SendToNew(kind) => self.ask_for_new_project(kind),
            Action::AskToPrint => self.asks_to_print = !self.is_kept_by_slider(),
            Action::SetPrint(print) => self.print = print,
            Action::Print(does) => {
                self.asks_to_print = false;
                if does {
                    self.ask_where_to_print();
                }
            }
            Action::Discard => self.go_on(),
            Action::KeepWorking => {
                self.next = None;
                if !self.is_bare {
                    self.close_choices();
                }
            }
            Action::TakeTheirs => self.take_theirs(),
            Action::KeepMine => self.keep_mine(),
            Action::DecideLater => self.decide_later(),
            Action::Quit => self.put_away(Next::Quit),
            Action::Delete => self.delete(),
            Action::Deselect => self.deselect(),
            Action::Resize(factor) => self.resize(factor),
            Action::Search(searches) => self.searches = searches,
            Action::Ran(label) => {
                self.searches = false;
                // Their settings show it.
                self.changed = true;
                self.recent.retain(|other| *other != label);
                self.recent.insert(0, label);
                self.recent.truncate(RECENT);
            }
            Action::Undo => self.undo(false),
            Action::Redo => self.undo(true),
            Action::ShowBones(show) => self.show_bones = show,
            Action::BoneStrength(strength) => {
                self.bone_strength = strength;
                self.tuning = Some(Tuning::Bones);
            }
            Action::Mirror(on) => self.set_mirror(on),
            Action::CopyAcross => self.copy_across(),
            Action::TurnMuscles => {
                self.stop_playing();
                self.changed |= self.studio.turn_muscles();
            }
            Action::FlipMuscles => {
                self.stop_playing();
                self.changed |= self.studio.flip_muscles();
            }
            Action::Row(pulls) => self.studio.pull_row(pulls),
            Action::Split => {
                self.stop_playing();
                if let Some(joint) = self.selected() {
                    match self.studio.cleave(joint) {
                        Ok(()) => {
                            self.selected = self.studio.split_joint().or(self.selected.take())
                        }
                        Err(why) => self.say(why),
                    }
                }
            }
            Action::Isolate => {
                let mut starts = self.studio.group_starts();
                if starts.is_empty() {
                    let joint = self.selected().map(|i| self.studio.handles()[i].joint);
                    starts.extend(self.limb_in_hand().or(joint));
                }
                if self.studio.isolate(&starts) {
                    self.reset_view();
                    self.changed = true;
                } else {
                    self.say("Pick limbs or joints with Select first, and then hide the rest.");
                }
            }
            Action::ShowAll => {
                self.studio.show_all();
                self.changed = true;
            }
            Action::Join => {
                if self.studio.join() {
                    self.changed = true;
                } else {
                    self.say("These two are too far apart to join.");
                }
            }
            Action::ResetView => self.reset_view(),
            Action::Face(face) => self.face(face),
            Action::Spin(spin) => self.spin(spin),
            Action::LookBack => self.look_back(),
            Action::Step => self.step(),
            Action::GoTo(at) => self.go_to(at),
            Action::ShowGround(shows) => self.show_ground(shows),
            Action::ShowHelp(shows) => self.show_help(shows),
            Action::OpenHelp(opens) => self.has_help_open = opens,
            Action::Prefer(what) => self.prefer(what),
            Action::Latch(keys) => {
                let is_done = keys == self.latched;
                self.latch(if is_done { Modifiers::default() } else { keys });
            }
            Action::Floor(floor) => {
                self.studio.set_floor(floor);
                // Its settings are only there while it is.
                self.ground = Some(Ground::on(self.studio.standing_on(), self.studio.flesh()));
                self.tuning = Some(Tuning::Floor);
            }
            Action::FloorToFeet => {
                self.finish_tuning();
                self.studio.floor_to_feet();
                self.show_ground(true);
                self.changed = true;
            }
            Action::ParkLight(parks) => self.park_light(parks),
            Action::MoveLight => self.start_aim(),
            Action::Play => self.toggle_playing(),
            Action::Relax => {
                self.pause();
                self.studio.relax();
            }
            Action::LookAtMe => {
                self.pause();
                self.studio.look_at(self.camera.eye());
                self.changed = true;
            }
            Action::Thickness(thickness) => {
                if let Some(handle) = self.selected() {
                    self.studio.set_thickness(handle, thickness);
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::Tone(tone) => {
                if let Some(handle) = self.selected() {
                    self.stop_playing();
                    if !self.studio.set_tone(handle, tone) {
                        self.say("Something else in the creature's file sets this tone.");
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::Bone(dial) => {
                if let Some(handle) = self.selected() {
                    self.stop_playing();
                    if !self.studio.shape_bone(handle, dial) {
                        self.say("Something else in the creature's file sets this bone.");
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::Crease(crease) => {
                if let Some(handle) = self.selected() {
                    self.stop_playing();
                    let is_whole = self.limb_in_hand().is_some();
                    if !self.studio.set_crease(handle, crease, is_whole) {
                        self.say("Something else in the creature's file sets these creases.");
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::AllSegments(all) => self.studio.sculpt_all_segments(all),
            Action::ExportGroup(name) => {
                self.stop_playing();
                let selected = self.selected();
                if let Err(why) = self.studio.put_in_export_group(selected, &name) {
                    self.say(why);
                }
                self.changed = true;
            }
            Action::PickExportGroup(name) => {
                self.stop_playing();
                self.pick(Tool::Select);
                self.deselect();
                self.studio.pick_export_group(&name);
            }
            Action::HideExportGroup(name, is_hidden) => {
                if self.studio.hide_group(&name, is_hidden) {
                    self.deselect();
                    self.changed = true;
                } else {
                    self.say("Then there would be nothing left to see.");
                }
            }
            Action::Curved(is_curved) => {
                self.stop_playing();
                if let Some(joint) = self.selected()
                    && !self.studio.set_curved(joint, is_curved)
                {
                    self.say(BENDING_STAYS);
                }
                self.changed = true;
            }
            Action::Straighten => {
                self.stop_playing();
                if let Some(joint) = self.selected()
                    && !self.studio.straighten(joint, true)
                {
                    self.say(BENDING_STAYS);
                }
                self.changed = true;
            }
            Action::Secondary(is_secondary) => {
                self.stop_playing();
                if let Some(joint) = self.selected()
                    && !self.studio.set_secondary(joint, is_secondary)
                {
                    self.say("Something else in the creature's file keeps this from changing.");
                }
                self.changed = true;
            }
            Action::Turning(kind) => {
                self.stop_playing();
                if let Some(joint) = self.turned()
                    && !self.studio.set_turning_kind(joint, kind)
                {
                    self.say(TURNING_STAYS);
                }
            }
            Action::SetLimits(sets_limits) => {
                if sets_limits && self.tool != Tool::Pose {
                    self.pick(Tool::Pose);
                }
                self.stop_playing();
                self.studio.set_sets_limits(sets_limits);
            }
            Action::StopHere | Action::GoFurther => {
                self.stop_playing();
                if let Some(joint) = self.turned() {
                    let changed = if action == Action::StopHere {
                        self.studio.stop_here(joint)
                    } else {
                        self.studio.go_further(joint)
                    };
                    if !changed {
                        self.say(TURNING_STAYS);
                    }
                    self.changed = true;
                }
            }
            Action::LockWay(way, locks) => {
                self.stop_playing();
                if let Some(joint) = self.turned()
                    && !self.studio.lock_way(joint, way, locks)
                {
                    self.say(TURNING_STAYS);
                }
            }
            Action::Room(room, angle) => {
                self.stop_playing();
                if let Some(joint) = self.turned() {
                    if !self.studio.set_room(joint, room, angle) {
                        self.say(TURNING_STAYS);
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::Wring(wring) => {
                self.stop_playing();
                if let Some(joint) = self.turned() {
                    if !self.studio.set_wring(joint, wring) {
                        self.say(TURNING_STAYS);
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::BendFollows(follows) => {
                self.stop_playing();
                if let Some(joint) = self.turned()
                    && !self.studio.set_bend_follows(joint, follows)
                {
                    self.say(TURNING_STAYS);
                }
            }
            Action::ShareTurning => {
                self.stop_playing();
                if let Some(joint) = self.turned()
                    && !self.studio.share_turning(joint)
                {
                    self.say(TURNING_STAYS);
                }
            }
            Action::Pull(pull) => self.studio.set_pull_kind(pull),
            Action::Growth(growth) => self.studio.set_growth(growth),
            Action::Drawn(drawn) => self.studio.set_drawn(drawn),
            Action::Pin(is_pinned) => {
                self.stop_playing();
                if let Some(handle) = self.pinnable() {
                    self.studio.set_pinned(handle, is_pinned);
                }
            }
            Action::Unpin => {
                self.stop_playing();
                self.studio.unpin();
            }
            Action::Heal => {
                self.stop_playing();
                if let Some(joint) = self.turned() {
                    self.studio.heal(joint);
                }
            }
            Action::LockGroup(locks) => {
                self.stop_playing();
                if !self.studio.lock_group(locks) {
                    self.say(TURNING_STAYS);
                }
            }
            Action::TieEnds(ties) => {
                self.stop_playing();
                if !self.studio.tie(ties) {
                    self.say("Something else in the creature's file ties these together.");
                }
                self.changed = true;
            }
            Action::Fat(fat) => {
                self.stop_playing();
                let has_changed = self.studio.set_fat(fat);
                self.check_fat(has_changed);
                self.tuning = Some(Tuning::Joint);
            }
            Action::Jiggle(jiggle) => {
                self.stop_playing();
                if !self.studio.set_jiggle(jiggle) {
                    self.say("Something else in the creature's file sets how loose this is.");
                }
                // To see what that does.
                self.studio.slap();
                let now = self.now();
                self.wobbled.get_or_insert(now);
                self.tuning = Some(Tuning::Joint);
            }
            Action::Squish(squish) => {
                self.stop_playing();
                if !self.studio.set_squish(squish) {
                    self.say("Something else in the creature's file sets how soft this is.");
                }
                self.tuning = Some(Tuning::Joint);
                self.changed = true;
            }
            Action::Tight(tight) => {
                self.stop_playing();
                if !self.studio.set_tight(tight) {
                    self.say("Something else in the creature's file sets how tight this is.");
                }
                self.tuning = Some(Tuning::Joint);
            }
            Action::LimbFollows(follows) => self.limb_follows = follows,
            Action::Taper(tapers) => {
                let mut brushes = self.studio.brushes();
                brushes.tapers = tapers;
                self.studio.set_brushes(brushes);
            }
            Action::Brush(width) => self.studio.set_brush(width),
            Action::Sculpt(brushes) if self.studio.has_stroke() => {
                let (brush, width) = (brushes.picked, brushes.width());
                self.studio.stroke_tune(brush, width, brushes.strength());
                self.tuning = Some(Tuning::Stroke);
                self.changed = true;
            }
            Action::Sculpt(brushes) => {
                self.studio.set_brushes(brushes);
                self.picks_strokes = false;
            }
            Action::PickStrokes(picks) => {
                self.studio.drop_stroke();
                self.picks_strokes = picks;
                self.changed = true;
            }
            Action::Hair(way) => {
                self.studio.set_hair_way(way);
                self.changed = true;
            }
            Action::MaskBrush(brush) => self.studio.set_mask_brush(brush),
            Action::GrowVeins | Action::OtherVeins => {
                if let Some(why) = self.studio.why_not_on_layer() {
                    self.say(format!(
                        "{why}. Pick another edit layer, or the plain creature."
                    ));
                    return;
                }
                self.stop_playing();
                self.studio.drop_stroke();
                let has_grown = match action {
                    Action::GrowVeins => self.studio.grow_veins(),
                    _ => self.studio.grow_other_veins(),
                };
                if !has_grown {
                    self.say("There is no skin here for veins to grow on.");
                }
                self.changed = true;
            }
            Action::Veins(look) => {
                // That would end the drag of a slider.
                if self.studio.has_stroke() {
                    self.studio.drop_stroke();
                }
                self.studio.tune_veins(look);
                self.tuning = Some(Tuning::Veins);
                self.changed = true;
            }
            Action::ClearVeins => {
                self.studio.drop_stroke();
                self.studio.clear_veins();
                self.changed = true;
            }
            Action::VeinsAllOver => self.studio.vein_everywhere(),
            Action::AddMask => self.studio.add_mask(),
            Action::PickSolid => self.studio.pick_solid(),
            Action::AddFat(name, kind) => {
                self.stop_playing();
                self.studio.add_fat(&name, kind);
                self.pick(Tool::Mask);
            }
            Action::FatKind(kind) => {
                self.tuning = Some(Tuning::Finish);
                self.studio.set_fat_kind(kind);
            }
            Action::PickMask(mask) => self.studio.pick_mask(mask),
            Action::RenameMask(..) | Action::RenameExpression(..) if self.drag.is_some() => {
                self.renamed = Some(action);
            }
            Action::RenameMask(mask, name) => {
                if !self.studio.rename_mask(mask, &name) {
                    self.say(match self.studio.is_hide_mask(mask) {
                        true => "Scales go by the name of this mask, so it has to stay.",
                        false => "A mask needs a name with at least one letter or number.",
                    });
                }
            }
            Action::ExportMask(exports) => {
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.export_mask(mask, exports);
                }
            }
            Action::MaskFinish(finish) => {
                if finish.is_some_and(|finish| finish.wears > 0) {
                    // There has to be something to wear down to.
                    self.studio.fill_inside();
                }
                self.tuning = Some(Tuning::Finish);
                self.studio.set_mask_finish(finish);
            }
            Action::MaskColor(color) => {
                self.tuning = Some(Tuning::Finish);
                let picked = self.studio.picked_mask();
                let finish = picked.and_then(|mask| self.studio.masks()[mask].finish);
                if let Some(finish) = finish {
                    let finish = finish.with_light(color.into());
                    self.studio.set_mask_finish(Some(finish));
                }
            }
            Action::MaskStrength(strength) => {
                self.tuning = Some(Tuning::Finish);
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.set_mask_strength(mask, strength);
                }
            }
            Action::MaskBlend(blend) => {
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.set_mask_blend(mask, blend);
                }
            }
            Action::MaskClings(clings) => {
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.cling_mask(mask, clings);
                }
            }
            Action::HideMask(is_hidden) => {
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.hide_mask(mask, is_hidden);
                }
            }
            Action::LockMask(is_locked) => {
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.lock_mask(mask, is_locked);
                }
            }
            Action::AddInside => self.studio.add_inside(),
            Action::Inside(within) => {
                self.tuning = Some(Tuning::Finish);
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.set_inside(mask, within);
                }
            }
            Action::Cuts(cuts) => {
                let mut brushes = self.studio.brushes();
                brushes.cuts = cuts;
                self.studio.set_brushes(brushes);
            }
            Action::BreaksBones(breaks) => {
                let mut brushes = self.studio.brushes();
                brushes.breaks_bones = breaks;
                self.studio.set_brushes(brushes);
            }
            Action::MoveMask(mask, is_up) => self.studio.move_mask(mask, is_up),
            Action::ClearMask(mask) => self.studio.clear_mask(mask),
            Action::RemoveMask(mask) => self.studio.remove_mask(mask),
            Action::ShapeSpot(only) => self.studio.shape_spot(only),
            Action::FattenSpot(only) => self.studio.fatten_spot(only),
            Action::Stuff(stuffs) => self.studio.stuff(stuffs),
            Action::SacFull(full) => self.tune_sac(|sac| sac.full = full),
            Action::SacSize(axis, size) => self.tune_sac(|sac| {
                if axis < 3 {
                    sac.size[axis] = size;
                }
            }),
            Action::DeleteSac => self.remove(Target::Sac),
            Action::DrawRibs(ribs) => self.studio.draw_ribs(ribs),
            Action::StretchSkin(stretches) => {
                self.studio.stretch_skin(stretches);
                self.studio.finish_dial();
            }
            Action::Ride(rides) => {
                self.studio.ride(rides);
                self.studio.finish_dial();
            }
            Action::Muscles(kind) => self.studio.set_muscle_kind(kind),
            Action::Piece(name) => {
                // It comes from the grid of prefabs, wherever the work was before.
                if self.choices.is_some() {
                    self.close_choices();
                    self.pick(Tool::Fan);
                }
                self.studio.set_feature(None);
                self.studio.set_piece(&name);
            }
            Action::GiveToAlike => {
                self.stop_playing();
                if let Some(handle) = self.selected()
                    && self.studio.give_to_alike(handle).is_none()
                {
                    self.say("Something else in the creature's file keeps this from being copied.");
                }
            }
            Action::KeepPiece => self.ask_where_to_keep(),
            Action::Feature(feature) => self.studio.set_feature(Some(feature)),
            Action::Pupil(pupil) => self.studio.set_pupil(pupil),
            Action::HideLook(look) => self.studio.wear_look(look),
            Action::HideZone(zone) => self.studio.set_hide_zone(zone),
            Action::PaintHide(is_painted) => self.studio.paint_hide(is_painted),
            Action::HideColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                self.studio
                    .set_hide_colors(self.bare([Stuff::Scale, Stuff::Mark], colors));
            }
            Action::Undress => {
                if !self.studio.undress() {
                    self.say("This comes from another creature.");
                }
            }
            Action::Ball(has_ball) => self.studio.set_ball(has_ball),
            Action::Socket(is_socket) => self.studio.set_socket(is_socket),
            Action::MouthColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                let colors = self.bare([Stuff::Mouth, Stuff::Tooth], colors.map(Vec3::from));
                self.studio.set_mouth_colors(colors);
            }
            Action::HairColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                self.studio
                    .set_hair_colors(self.bare([Stuff::HairRoot, Stuff::HairTip], colors));
            }
            Action::StyleAllHair => self.studio.style_all(),
            Action::EyeColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                let colors = self.bare([Stuff::Iris, Stuff::Eye], colors.map(Vec3::from));
                self.studio
                    .set_eye_colors(colors.map(|color| color.to_array()));
            }
            Action::SolidColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                if let Some(handle) = self.selected()
                    && let Some((solid, form)) = self.studio.solid(handle)
                {
                    let colors = colors.map(|color| light(color.into()));
                    let colors = self.bare([Stuff::Claw, Stuff::ClawTip], colors);
                    let [color, tip_color] = colors.map(shown);
                    // A second color that was just picked should show.
                    let fade = match form.fade == 0.0 && tip_color != form.tip_color {
                        true => 1.0,
                        false => form.fade,
                    };
                    let form = Form {
                        color,
                        tip_color,
                        fade,
                        ..form
                    };
                    self.studio.set_solid(handle, solid, form);
                }
            }
            Action::GapColor(color) => {
                self.tuning = Some(Tuning::Dial);
                if let Some(handle) = self.selected()
                    && let Some((solid, form)) = self.studio.solid(handle)
                {
                    let [color] = self.bare([Stuff::Flesh], [light(color.into())]);
                    let form = Form {
                        seat_color: shown(color),
                        ..form
                    };
                    self.studio.set_solid(handle, solid, form);
                }
            }
            Action::WholeLimb => {
                self.is_whole = true;
                self.studio.open_solid(None);
                self.changed = true;
            }
            Action::ItsPoints => {
                self.is_whole = false;
                self.studio.open_solid(self.selected());
                self.changed = true;
            }
            Action::Link { all } => {
                let group = self.studio.group_limbs();
                if group.len() > 1 {
                    self.studio.link(&group);
                } else if let Some(limb) = self.limb_in_hand() {
                    let limbs = if all {
                        self.studio.limbs_like(limb)
                    } else {
                        vec![limb]
                    };
                    self.studio.link(&limbs);
                }
            }
            Action::ReleaseLink => self.studio.release_link(),
            Action::StartOver(starts_over) => self.studio.set_starts_over(starts_over),
            Action::DuplicateToAll => {
                if let Some(first) = self.studio.finished() {
                    let others = self.studio.others_like(first);
                    self.duplicate(&others);
                }
            }
            Action::Dial(index, value) => {
                self.tuning = Some(Tuning::Dial);
                match self.tunes() {
                    Tunes::Row => self.studio.set_row_dial(index, value),
                    Tunes::Split => self.studio.set_split_dial(index, value),
                    Tunes::Strap => self.studio.set_strap_dial(index, value),
                    Tunes::Plate => self.studio.set_dial(index, value),
                    Tunes::String => self.studio.set_string_dial(index, value),
                    Tunes::Loose => self.loosen(value),
                    Tunes::Fan => self.studio.set_fan_dial(index, value),
                    Tunes::Eye => self.studio.set_eye_dial(index, value),
                    Tunes::Skin => self.studio.set_hide_dial(index, value),
                    Tunes::Mouth => self.studio.set_mouth_dial(index, value),
                    Tunes::Lock => self.studio.set_lock_dial(index, value),
                    Tunes::Web => {
                        if !self.studio.set_web_dial(index, value) {
                            self.say("This skin comes from another creature.");
                        }
                    }
                    Tunes::Limb => {
                        self.stop_playing();
                        let whole = self.limb_in_hand();
                        // Those of the whole limb come first.
                        let index = match whole {
                            Some(first) if index < WHOLE => {
                                if !self.studio.set_whole_limb_dial(first, index, value) {
                                    self.say("The creature's file sets how big this limb is.");
                                }
                                self.changed = true;
                                return;
                            }
                            Some(_) => index - WHOLE,
                            None => index,
                        };
                        if let Some(joint) = self.selected()
                            && let Err(why) = self.studio.set_limb_dial(joint, index, value)
                        {
                            self.say(why);
                        }
                    }
                    Tunes::Shape => self.studio.set_shape_reach(value),
                    Tunes::Nothing => {}
                }
            }
            Action::Slider(name, value) => {
                self.stop_playing();
                self.studio.set_slider(&name, value);
                self.tuning = Some(Tuning::Joint);
            }
            Action::OpenFace(index, to) => {
                self.pause();
                self.studio.set_face_dial(index, to);
                self.tuning = Some(Tuning::Expression);
            }
            Action::OpenFaces { jaws, open } => {
                self.pause();
                self.studio.open_faces(jaws, open);
                self.changed = true;
            }
            Action::Express(name, share) => {
                self.pause();
                self.studio.express(&name, share);
                self.tuning = Some(Tuning::Expression);
            }
            Action::NewExpression(text) => {
                self.stop_playing();
                self.pick(Tool::Pose);
                self.select(None);
                let name = expressions::name_from(&text);
                if !name.is_some_and(|name| self.studio.new_expression(&name)) {
                    self.say(NAME_NEEDED);
                }
            }
            Action::EditExpression(name) => {
                self.stop_playing();
                self.pick(Tool::Pose);
                self.select(None);
                self.studio.edit_expression(&name);
            }
            Action::RenameExpression(old, text) => {
                let name = expressions::name_from(&text);
                if !name.is_some_and(|name| self.studio.rename_expression(&old, &name)) {
                    self.say(NAME_NEEDED);
                }
            }
            Action::DeleteExpression(name) => {
                self.stop_playing();
                if !self.studio.delete_expression(&name) {
                    self.say("This expression comes from another creature.");
                }
            }
            Action::FinishExpression => self.studio.finish_expression(),
            Action::CancelExpression => self.studio.cancel_expression(),
            Action::PullSkin(pulls) => self.studio.set_pulls_skin(pulls),
            Action::PoseEyes(together) => self.studio.set_eyes_together(together),
            Action::ResetSliders => {
                self.stop_playing();
                self.studio.reset_sliders();
            }
            Action::ShuffleSliders => {
                self.stop_playing();
                self.studio.shuffle_sliders();
            }
            Action::Height(text) => {
                let height = self.tall.unwrap_or(1.0) * self.studio.scale();
                let unit = self.studio.unit();
                let unit = unit.unwrap_or(Unit::fitting(height.into()));
                self.stop_playing();
                match unit.parse(&text) {
                    Some(height) if self.studio.set_height(height) => {}
                    _ => self.say("That is no size. Try 80 m, 12 mm or 6 ft 2 in."),
                }
            }
            Action::Unit(unit) => {
                self.stop_playing();
                self.studio.set_unit(unit);
            }
            Action::NewSlider => self.start_slider(None),
            Action::EditSlider(name) => self.start_slider(Some(&name)),
            Action::FinishSlider(label, group) => self.finish_slider(&label, &group),
            Action::CancelSlider => {
                self.stop_playing();
                self.studio.cancel_slider();
                self.message = None;
            }
            Action::DeleteSlider(name) => {
                self.stop_playing();
                let mut all = self.studio.sliders().into_iter();
                let gone = all.find(|slider| slider.name == name);
                if self.studio.delete_slider(&name)
                    && let Some(gone) = gone
                {
                    self.say(format!("Deleted {}. Undo brings it back.", gone.label));
                }
            }
            Action::NewLayer => {
                self.stop_playing();
                if self.studio.add_layer() {
                    self.say("Everything but poses goes on this edit layer now.");
                }
            }
            Action::PickLayer(name) => {
                self.studio.pick_layer(name.as_deref());
                self.message = None;
            }
            Action::SetLayer(name, state) => {
                self.stop_playing();
                self.studio.set_layer(&name, state);
            }
            Action::CopyLayer(name) => {
                self.stop_playing();
                self.studio.copy_layer(&name);
            }
            Action::MergeLayer(name) => {
                self.stop_playing();
                if let Err(why) = self.studio.merge_layer(&name) {
                    self.say(why);
                }
            }
            Action::TurnLayer(name, is_layer) => {
                self.stop_playing();
                self.studio.turn_layer(&name, is_layer);
            }
            Action::NameSlider(name) => {
                self.forms += 1;
                self.naming = Some(name);
            }
            Action::LabelSlider(label, group) => {
                if let Some(name) = self.naming.take() {
                    self.stop_playing();
                    self.studio.label_slider(&name, &label, &group);
                }
            }
            Action::KeepName => self.naming = None,
            Action::Record(true) => self.record(),
            Action::Record(false) => self.stop_recording(),
            Action::Mark => self.mark(),
            Action::SayWhy(text) => self.say_why(&text),
        }
        self.changed = true;
    }

    pub(super) fn pick(&mut self, tool: Tool) {
        self.plugins.open = None;
        self.latch(Modifiers::default());
        self.studio.pull_row(false);
        self.studio.set_sets_limits(false);
        self.studio.drop_stroke();
        self.studio.set_hair_way(HairWay::Pull);
        // It only makes something new while a key is held.
        self.picks_strokes = tool == Tool::Vein;
        self.studio.show_veins(tool == Tool::Vein);
        if tool != Tool::Pose {
            self.studio.finish_expression();
        }
        self.animate.is_on &= tool == Tool::Pose;
        self.tool = tool;
        let depth = tool.nearest(self.studio.depth());
        self.studio.set_depth(depth);
        self.studio.drop_line();
        self.studio.show_masks(tool == Tool::Mask);
        self.message = None;
        if tool == Tool::Fan
            && let Some(problem) = self.studio.find_pieces().first()
        {
            self.say(format!("A piece cannot be used. {problem}"));
        }
        self.stop_playing();
        self.studio.rest_beats();
        self.warm_plug();
        self.changed = true;
    }

    /// Goes down into the body, or back out. A tool that does nothing there is put away.
    pub(super) fn go_down_to(&mut self, depth: Anatomy) {
        if depth == self.studio.depth() {
            return;
        }
        self.stop_playing();
        if !self.tool.works_at(depth) {
            let tool = if depth == Anatomy::Rig {
                Tool::Pose
            } else {
                Tool::Sculpt
            };
            self.pick(tool);
        }
        self.studio.drop_line();
        self.studio.set_depth(depth);
        self.changed = true;
    }

    pub(super) fn start_slider(&mut self, slider: Option<&str>) {
        self.stop_playing();
        self.naming = None;
        if self.studio.start_slider(slider) {
            self.forms += 1;
            self.unfolds = true;
            self.say("Everything you reshape now goes into the slider, until you press Done.");
        }
    }

    pub(super) fn finish_slider(&mut self, label: &str, group: &str) {
        self.stop_playing();
        match self.studio.finish_slider(label, group) {
            Ok(left_out) => {
                // What is left in the panel is the new slider.
                self.pick_part(None);
                self.message = None;
                if !left_out.is_empty() {
                    let left_out = left_out.join(", ");
                    self.say(format!(
                        "A slider can't change this, so it stays: {left_out}"
                    ));
                }
            }
            Err(why) => self.say(why),
        }
    }

    /// Whether a slider has to be finished before anything can happen to the whole creature.
    /// Tells the artist if so.
    pub(super) fn is_kept_by_slider(&mut self) -> bool {
        let is_shaping = self.studio.is_shaping();
        if is_shaping {
            self.unfolds = true;
            self.say("Finish the slider first. Press Done or Cancel on the right.");
        }
        is_shaping
    }

    pub(super) fn set_mirror(&mut self, on: bool) {
        if !self.studio.can_mirror() {
            return self.say("The demo arm has only one side. Start a new creature to mirror.");
        }
        self.stop_playing();
        self.studio.turn_mirror(on);
        self.say(if on {
            "Mirror is on. New parts and changes go on both sides."
        } else {
            "Mirror is off. Each side is on its own."
        });
    }

    pub(super) fn finish_tuning(&mut self) {
        match self.tuning.take() {
            Some(Tuning::Joint) => self.studio.drop_joint(),
            Some(Tuning::Veins) => self.studio.veins_release(),
            Some(Tuning::Stroke) => self.studio.stroke_release(),
            Some(Tuning::Finish) => self.studio.finish_release(),
            Some(Tuning::Expression) => self.studio.face_release(),
            Some(Tuning::Floor) => self.studio.release_floor(),
            Some(Tuning::Bones | Tuning::Clay) if self.travel.is_replay => {}
            Some(Tuning::Bones | Tuning::Clay) => {
                let choices = self.choices_now();
                self.prefs.keep(&choices);
            }
            Some(Tuning::Dial) => match self.tunes() {
                Tunes::Row => self.studio.finish_row_dial(),
                Tunes::Split => self.studio.finish_split_dial(),
                Tunes::Strap => self.studio.finish_strap_dial(),
                Tunes::Plate => self.studio.finish_dial(),
                Tunes::String => self.studio.finish_string_dial(),
                Tunes::Fan => {
                    if !self.studio.fan_release() {
                        self.say(FAN_STAYS);
                    }
                }
                Tunes::Eye => self.studio.eye_release(),
                Tunes::Skin => self.studio.hide_release(),
                Tunes::Mouth => self.studio.jaw_release(),
                Tunes::Lock => {
                    self.studio.lock_release();
                }
                Tunes::Web => self.studio.web_release(),
                Tunes::Limb => {
                    self.studio.limb_release();
                    self.studio.release_muscle();
                    self.studio.drop_joint();
                }
                Tunes::Loose | Tunes::Shape | Tunes::Nothing => {}
            },
            None => return,
        }
        self.changed = true;
        self.redraw();
    }
}
