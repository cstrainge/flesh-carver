//! What the window shows about the app right now.

use super::*;

impl App {
    /// Colors of the creature as they look now. Those that nobody picked are the clay's.
    fn in_clay<const N: usize>(&self, stuff: [Stuff; N], colors: [Vec3; N]) -> [Vec3; N] {
        let shades = self.studio.shades();
        std::array::from_fn(|i| shades.worn(stuff[i], colors[i]))
    }

    /// The other way around. When one of two is picked, the other one stays clay.
    pub(super) fn bare<const N: usize>(&self, stuff: [Stuff; N], colors: [Vec3; N]) -> [Vec3; N] {
        let shades = self.studio.shades();
        std::array::from_fn(|i| shades.bare(stuff[i], colors[i]))
    }

    pub fn desk(&self) -> Desk<'_> {
        let [width, height] = self.sheet.size.map(|side| side as f32);
        let selected = self.selected();
        let pixels = |at: &Vec3| {
            let [x, y] = self.camera.locate(*at);
            [0.5 * width + x * height, (0.5 - y) * height]
        };
        let strings = match self.tool {
            Tool::String | Tool::Cut if self.playing.is_none() => self.studio.strings(&self.camera),
            _ => Vec::new(),
        };
        let strings = strings.iter().map(|string| desk::Line {
            points: string.points.iter().map(pixels).collect(),
            bunch: string.bunch.iter().map(pixels).collect(),
            bead: string.bead.as_ref().map(pixels),
            pull: string.pull,
        });
        let beats = match self.tool {
            Tool::String => self.studio.beats(),
            _ => Vec::new(),
        };
        let beats = beats.into_iter().map(|beat| desk::Heart {
            at: [
                0.5 * width + beat.at[0] * height,
                (0.5 - beat.at[1]) * height,
            ],
            size: HANDLE_REACH * (height / 900.0).max(1.0),
            full: beat.full,
            is_held: beat.is_held,
            is_spare: beat.is_spare,
        });
        let knots = match self.tool {
            Tool::Select | Tool::Muscle if self.playing.is_none() => {
                let reach = self.reach();
                let mut knots = self.studio.muscle_knots(&self.camera, reach);
                if self.tool == Tool::Muscle && self.makes() {
                    knots.extend(self.studio.spare_knots(&self.camera, reach));
                }
                knots
            }
            _ => Vec::new(),
        };
        // What a drag from a spare dot made takes over from it.
        let made = match self.held_knot {
            Some(KnotKind::Spare(gap)) => Some(KnotKind::Bulge(gap)),
            Some(KnotKind::SpareBend(gap)) => Some(KnotKind::Bend(gap)),
            _ => None,
        };
        let made = made.filter(|_| self.studio.has_strap_in_hand());
        let mut dots: Vec<_> = knots
            .iter()
            .map(|knot| desk::Dot {
                at: pixels(&knot.at),
                look: match knot.kind {
                    KnotKind::End(_) => Look::End,
                    KnotKind::Bulge(_) => Look::Bulge,
                    KnotKind::Spare(_) => Look::Between,
                    KnotKind::Bend(_) => Look::Bend,
                    KnotKind::SpareBend(_) => Look::BendMore,
                    KnotKind::Thick(_) => Look::Thick,
                    KnotKind::Wide => Look::Wide,
                },
                is_hot: [self.held_knot, made].contains(&Some(knot.kind)),
            })
            .collect();
        dots.extend(self.limb_bulges().into_iter().map(|(end, at)| {
            let is_held = self.studio.is_sliding_bulge() && self.muscled_end() == Some(end);
            desk::Dot {
                at: pixels(&at),
                look: Look::Bulge,
                is_hot: is_held || self.is_pointing_at(at),
            }
        }));
        dots.extend(self.hinted.iter().map(|at| desk::Dot {
            at: pixels(at),
            look: Look::End,
            is_hot: self.is_pointing_at(*at),
        }));
        let on_window = |[x, y]: [f32; 2]| [0.5 * width + x * height, (0.5 - y) * height];
        let is_working = self.playing.is_none();
        if is_working && matches!(self.tool, Tool::Select | Tool::Plate) {
            let reach = self.reach();
            let corners = self.studio.corner_dots(&self.camera, reach);
            dots.extend(corners.iter().map(|dot| desk::Dot {
                at: on_window(dot.at),
                look: match dot.grip {
                    _ if dot.is_doomed => Look::Doomed,
                    Grip::Between(_) => Look::Between,
                    _ if dot.is_sharp => Look::Point,
                    _ => Look::Bulge,
                },
                is_hot: self.grip == Some(dot.grip),
            }));
        }
        if is_working
            && self.drag.is_none()
            && let Some(limb) = self.limb_to_split()
        {
            let places = self.studio.joint_places(limb, &self.camera, self.reach());
            dots.extend(places.iter().map(|(end, at)| desk::Dot {
                at: pixels(at),
                look: Look::Between,
                is_hot: self.splits == Some(*end),
            }));
        }
        if is_working && let Some(limb) = self.limb_to_bend() {
            let bows = self.studio.bow_dots(limb, &self.camera, self.reach());
            dots.extend(bows.iter().map(|dot| desk::Dot {
                at: pixels(&dot.at),
                look: if dot.is_bent {
                    Look::Bend
                } else {
                    Look::BendMore
                },
                is_hot: self.bends == Some(dot.end),
            }));
        }
        if is_working && self.tool == Tool::Fuse {
            let hot = self.meeting_under_cursor().map(|meeting| meeting.limbs);
            dots.extend(self.studio.meetings().iter().map(|meeting| desk::Dot {
                at: pixels(&meeting.at),
                look: match meeting.is_fused {
                    true => Look::Fused,
                    false => Look::Touching,
                },
                is_hot: hot.as_ref() == Some(&meeting.limbs),
            }));
        }
        if is_working
            && self.tool == Tool::Hair
            && !self.studio.is_pulling_lock()
            && !self.combs()
            && !self.studio.paints_hair()
        {
            let hot = self
                .touch()
                .and_then(|(at, reach)| self.studio.lock_dot_near(&self.camera, at, reach));
            let places = self.studio.lock_dots();
            dots.extend(places.iter().enumerate().map(|(i, at)| desk::Dot {
                at: pixels(at),
                look: if i == 0 { Look::End } else { Look::Bulge },
                is_hot: hot == Some(i),
            }));
        }
        if is_working && self.tool == Tool::Pose {
            dots.extend(
                self.studio
                    .tug_dots()
                    .iter()
                    .map(|(at, is_picked)| desk::Dot {
                        at: pixels(at),
                        look: Look::Bulge,
                        is_hot: *is_picked,
                    }),
            );
            // Where a drag would take hold of the skin, and not of what is under it.
            if self.drag.is_none() && self.hovered.is_none() && self.studio.shaped().is_some() {
                let ray = self.ray(self.cursor);
                let skin = self.studio.skin_under(&self.camera, ray);
                dots.extend(skin.map(|at| desk::Dot {
                    at: pixels(&at),
                    look: Look::Bulge,
                    is_hot: true,
                }));
            }
        }
        let shows_muscles = is_working && matches!(self.tool, Tool::Select | Tool::Muscle);
        let gizmo = (is_working && self.tool == Tool::Select)
            .then(|| {
                let joint = || Some(self.studio.joint_gizmo(self.selected()?, &self.camera));
                let limb = || self.studio.limb_gizmo(self.limb_in_hand()?, &self.camera);
                let group = self.studio.group_gizmo(&self.camera);
                group
                    .or_else(|| self.studio.gizmo(&self.camera))
                    .or_else(limb)
                    .or_else(joint)
            })
            .flatten()
            .or_else(|| {
                self.studio
                    .muscle_gizmo(&self.camera)
                    .filter(|_| shows_muscles)
            });
        if shows_muscles {
            let ends = self.studio.muscle_ends(&self.camera);
            dots.extend(ends.into_iter().map(|(grip, at)| desk::Dot {
                at: on_window(at),
                look: Look::End,
                is_hot: self.grip == Some(grip),
            }));
        }
        let gizmo = gizmo.map(|gizmo| desk::Handles {
            middle: on_window(gizmo.middle),
            arrows: gizmo
                .arrows
                .into_iter()
                .map(|(grip, line)| (grip, line.into_iter().map(on_window).collect()))
                .collect(),
            ring: gizmo.ring.map(|ring| ring * height),
            knob: on_window(gizmo.knob),
            aim: gizmo.aim.map(on_window),
            dots: gizmo
                .dots
                .into_iter()
                .map(|(grip, dot)| (grip, on_window(dot)))
                .collect(),
            hot: self.grip,
        });
        let mut marks = match self.tool {
            Tool::Select if is_working => self.studio.group_marks(),
            _ => Vec::new(),
        };
        if is_working && let Some(limb) = self.limb_in_hand() {
            marks.push(self.studio.limb_outline(limb, &self.camera));
        }
        if shows_muscles {
            marks.extend(self.studio.muscle_marks());
        }
        if is_working && self.tunes() == Tunes::Web {
            marks.extend(self.studio.web_marks());
        }
        if is_working && self.tool == Tool::Fat && self.studio.stuffs() {
            marks.extend(self.studio.sac_lines());
        }
        if self.tool == Tool::Web && self.studio.has_line() {
            marks.push(self.studio.web_line());
        }
        // Its lines would cover what is changing.
        let changes_stroke = self.is_over_panel()
            || self.tuning == Some(Tuning::Stroke)
            || matches!(self.drag, Some((_, Drag::Stroke)));
        if is_working && self.picks_strokes && !changes_stroke {
            marks.extend(self.studio.stroke_lines(None));
        }
        if is_working && self.tool == Tool::Hair && self.drag.is_none() {
            marks.extend(self.studio.lock_lines(None));
        }
        let mut others = Vec::new();
        if is_working && self.tool == Tool::Duplicate {
            let first = self.studio.finished();
            marks.extend(
                first
                    .into_iter()
                    .flat_map(|limb| self.studio.tree_lines(limb)),
            );
            let hot = self.limb_to_duplicate().into_iter();
            others.extend(hot.flat_map(|limb| self.studio.tree_lines(limb)));
        }
        if is_working && self.drag.is_none() {
            // What a click would pick, unless a handle or another part is in front of it.
            let hot = self.hovered.filter(|_| self.tool == Tool::Select);
            let hot = hot.filter(|_| self.grip.is_none());
            let hot = hot.filter(|joint| self.studio.is_tucked(*joint));
            let hot = hot.and_then(|joint| self.studio.whole_limb(joint));
            let hot = hot.filter(|limb| self.limb_in_hand() != Some(*limb));
            others.extend(hot.map(|limb| self.studio.limb_outline(limb, &self.camera)));
            let segment = self.segment_under_cursor();
            others.extend(segment.map(|name| self.studio.segment_line(&name)));
        }
        let marks = marks.iter().map(|mark| mark.iter().map(pixels).collect());
        let faint = self
            .stroke_under
            .map(|stroke| self.studio.stroke_lines(Some(stroke)));
        let linked = matches!(self.tool, Tool::Select).then(|| self.studio.linked_lines());
        let faint = faint.into_iter().chain(linked).chain([others]).flatten();
        let faint = faint.map(|line| line.iter().map(pixels).collect());
        let corner = |at: Point| [at.x as f32, at.y as f32];
        // How wide the brush is on the skin under the pointer.
        let shift = self.modifiers.shift_key();
        let (brushes, paint) = (self.studio.brushes(), self.studio.mask_brush());
        let paints = self.paints();
        let (width, strength) = match self.tool {
            _ if paints => (self.studio.mask_width(), paint.strength),
            _ => (self.studio.sculpt_width(), brushes.strength().abs()),
        };
        let own = Deed::new(brushes.picked, brushes.strength() < 0.0);
        let own = match self.tool {
            _ if paints => Deed::new(Brush::Paint, false),
            _ => own,
        };
        // What is being done stays, whatever is held by now.
        let deed = self.studio.deed().unwrap_or(match self.tool {
            Tool::Sculpt if shift && !self.has_command() => Deed::new(Brush::Smooth, false),
            _ => Deed::new(own.brush, own.is_other != self.digs()),
        });
        let shown = match deed.brush {
            Brush::Paint => paint.strength,
            brush => brushes.shown(brush),
        };
        let look = deed.look();
        let has_ring = match self.tool {
            Tool::Sculpt => !self.picks_strokes && deed.brush != Brush::Trim,
            _ => paints,
        };
        let comb = || {
            let place = self.place(self.cursor);
            let (at, width) = if self.combs() {
                let at = self.studio.comb_place(&self.camera, place)?;
                (at, self.studio.comb_width())
            } else {
                let ray = self.camera.ray(place[0], place[1]);
                let at = self.studio.seen().raycast(self.camera.eye(), ray)?;
                (at, self.studio.hair_brush_width())
            };
            let edge = at + self.camera.axes()[0] * width;
            let [middle, edge] = [at, edge].map(|p| pixels(&p));
            Some(desk::Ring {
                echoes: Vec::new(),
                at,
                middle,
                radius: (edge[0] - middle[0]).hypot(edge[1] - middle[1]),
                // Empty, to see the hair in it.
                strength: 0.0,
                color: Deed::new(Brush::Hair, false).look().color,
                label: None,
            })
        };
        let ring = (is_working && has_ring && self.aim.is_none() && !self.is_over_panel())
            .then(|| {
                let ray = self.ray(self.cursor);
                let hit = self.studio.seen().raycast(self.camera.eye(), ray)?;
                let [right, _, _] = self.camera.axes();
                let edge = pixels(&(hit + right * width));
                let middle = pixels(&hit);
                let echoes = match self.tool {
                    Tool::Sculpt => self.studio.linked_places(hit),
                    _ => Vec::new(),
                };
                let echoes = echoes.iter().map(|(at, bigger)| {
                    let [middle, edge] = [*at, *at + right * width * *bigger].map(|p| pixels(&p));
                    let radius = (edge[0] - middle[0]).hypot(edge[1] - middle[1]);
                    (middle, radius)
                });
                Some(desk::Ring {
                    echoes: echoes.collect(),
                    at: hit,
                    middle,
                    radius: (edge[0] - middle[0]).hypot(edge[1] - middle[1]),
                    strength: shown,
                    color: look.color,
                    label: match (self.has_command(), shift) {
                        (false, _) => (deed != own).then(|| look.label.to_owned()),
                        (true, true) => Some(format!("{:.0}%", 100.0 * strength)),
                        (true, false) => Some(format!("{:.1} cm", 200.0 * width)),
                    },
                })
            })
            .flatten();
        let has_comb = self.combs() || self.paints_hair();
        let has_comb = is_working && has_comb && !self.is_over_panel();
        let ring = ring.or_else(|| has_comb.then(comb).flatten());
        Desk {
            plugged: &self.plugins.list,
            open_plug: (self.plugins.list.iter())
                .find(|p| self.plugins.open.as_ref() == Some(&p.id))
                .filter(|p| p.tool.is_none()),
            is_plugin_at_work: self.is_plugin_at_work(),
            camera: self.camera,
            turns: self.turn.and_then(|turn| turn.axis),
            spindle: self.spindle(pixels),
            can_look_back: !self.looks.is_empty(),
            whole: self.whole(),
            is_close: self.is_close(),
            can_step_in: self.spot.is_some(),
            shows_ground: self.shows_ground,
            keymap: &self.keymap,
            shows_help: self.shows_help,
            has_help_open: self.has_help_open,
            held: self.modifiers,
            latched: self.latched,
            paints: self.paints(),
            floor: self.ground.map(|ground| ground.floor),
            floor_range: {
                let (center, radius) = self.studio.flesh().bounding_sphere();
                [center.y - 1.5 * radius, center.y + 1.5 * radius]
            },
            parked: self.parked,
            sun: self.sun(on_window),
            ring,
            marks: marks.collect(),
            faint: faint.collect(),
            picks_strokes: self.picks_strokes,
            has_lock: self.studio.has_lock(),
            hair_way: self.studio.hair_way(),
            hair_colors: self.in_clay([Stuff::HairRoot, Stuff::HairTip], self.studio.hair_colors()),
            has_hair: !self.studio.locks_of_hair().is_empty(),
            has_stroke: self.studio.has_stroke(),
            veins: self.studio.vein_look(),
            has_veins: self.studio.has_veins(),
            veined: self.studio.vein_limb(),
            can_join: self.studio.can_join(),
            cut: self
                .studio
                .cut_in_hand()
                .map(|ends| ends.each_ref().map(pixels)),
            trim: self.trim_line(),
            frame: matches!(self.drag, Some((_, Drag::Box)))
                .then(|| [self.grabbed_at, self.cursor].map(corner)),
            limits: self.limits_on(on_window),
            locks: match self.tool {
                Tool::Select | Tool::Pose | Tool::Stretch if self.show_bones => {
                    let picked = self.selected.as_ref();
                    let picked = picked.and_then(|name| self.studio.handle_named(name));
                    let apart = 3.0 * self.reach();
                    let wanted = [self.hovered, picked];
                    let locks = self.studio.locks_to_show(&self.camera, wanted, apart);
                    locks
                        .into_iter()
                        .map(|(at, stands_out)| (on_window(at), stands_out))
                        .collect()
                }
                _ => Vec::new(),
            },
            pins: if self.tool == Tool::Pose && self.show_bones {
                self.studio.pins().iter().map(pixels).collect()
            } else {
                Vec::new()
            },
            cracks: if self.tool == Tool::Pose && self.show_bones {
                self.studio.cracks().iter().map(pixels).collect()
            } else {
                Vec::new()
            },
            stopped: self.studio.stopped().iter().map(pixels).collect(),
            drawn: self.studio.drawn_line().iter().map(pixels).collect(),
            pull: self.studio.pull_kind(),
            growth: self.studio.growth(),
            drawn_limb: self.studio.drawn(),
            is_pinned: self.pinnable().map(|handle| self.studio.is_pinned(handle)),
            is_broken: self
                .turned()
                .is_some_and(|joint| self.studio.is_broken(joint)),
            stop: self.turned().and_then(|joint| self.studio.stop(joint)),
            glides: self.glide_rim().iter().map(pixels).collect(),
            turning: self.turned().map(|joint| self.studio.turning_kind(joint)),
            sets_limits: self.tool == Tool::Pose && self.studio.sets_limits(),
            locked_ways: self
                .turned()
                .map_or([false; 3], |joint| self.studio.locked_ways(joint)),
            rooms: Room::ALL
                .into_iter()
                .filter_map(|room| Some((room, self.studio.room(self.turned()?, room)?)))
                .collect(),
            bend_follows: self
                .turned()
                .and_then(|joint| self.studio.bend_follows(joint)),
            can_share_turning: self
                .turned()
                .is_some_and(|joint| self.studio.can_share_turning(joint)),
            isolated: self.studio.isolated().map(<[_]>::len),
            can_isolate: self.studio.isolated().is_none()
                && (self.selected().is_some() || !self.studio.group_starts().is_empty()),
            is_group_locked: match self.tool {
                Tool::Select => self.studio.is_group_locked(),
                _ => None,
            },
            is_tied: match self.tool {
                Tool::Select => self.studio.is_tied(),
                _ => None,
            },
            bonds: match self.tool {
                Tool::Select | Tool::Pose | Tool::Stretch if self.show_bones => {
                    let bonds = self.studio.bonds().into_iter();
                    bonds.map(|ends| ends.each_ref().map(pixels)).collect()
                }
                _ => Vec::new(),
            },
            hearts: beats.collect(),
            ghost: self.weight_ghost().map(|ghost| desk::Ghost {
                bones: ghost
                    .bones
                    .iter()
                    .map(|ends| ends.each_ref().map(pixels))
                    .collect(),
                weight: [ghost.weight, ghost.below].each_ref().map(pixels),
            }),
            dots,
            gizmo,
            draws_ribs: self.studio.draws_ribs(),
            has_line: self.studio.has_line(),
            skin_stretches: self.studio.skin_stretches(),
            rides: self.studio.rides(),
            sketch: self.studio.plate_edge().iter().map(pixels).collect(),
            strings: strings.collect(),
            tool: self.tool,
            depth: self.studio.depth(),
            has: Anatomy::ALL.map(|what| self.studio.has(what)),
            name: self.name(),
            saved: match &self.save_error {
                _ if !self.studio.can_save() => Saved::Never,
                Some(why) => Saved::Failed(why),
                None if self.is_unsaved => Saved::No,
                None if self.is_new => Saved::New,
                None => Saved::Yes,
            },
            asks_to_save: self.next.is_some(),
            asks_which: self.asks_which(),
            can_undo: self.studio.can_undo(),
            can_redo: self.studio.can_redo(),
            show_bones: self.show_bones,
            bone_strength: self.bone_strength,
            clay: self.clay,
            is_mirrored: self.studio.is_mirrored(),
            can_mirror: self.studio.can_mirror(),
            can_play: self.studio.can_play(),
            is_playing: self.playing.is_some(),
            is_posed: self.studio.is_posed(),
            has_gaze: self.studio.has_gaze(),
            face_dials: self.studio.face_dials(),
            face: self.face.as_ref().map(|part| {
                let [edge, way] = self.studio.face_lines(part);
                let line = |line: Vec<Vec3>| line.iter().map(pixels).collect();
                FaceMark {
                    part: part.clone(),
                    edge: line(edge),
                    way: line(way),
                }
            }),
            can_animate: self.animate.has_line,
            timeline: self.timeline(),
            thickness: selected
                .filter(|_| self.sets_thickness() && self.limb_in_hand().is_none())
                .map(|h| self.studio.thickness(h)),
            export_group: (self.tool == Tool::Select)
                .then(|| self.studio.export_group(selected))
                .flatten(),
            all_segments: (self.tool == Tool::Sculpt && self.studio.has_segments())
                .then(|| self.studio.sculpts_all_segments()),
            hidden_groups: self.studio.hidden_groups().to_vec(),
            export_groups: match self.tool {
                Tool::Select => self.studio.export_groups(),
                _ => Vec::new(),
            },
            is_curved: selected
                .filter(|_| self.sets_thickness())
                .and_then(|handle| self.studio.is_curved(handle)),
            has_bow: selected
                .filter(|_| self.sets_thickness())
                .is_some_and(|handle| self.studio.has_bow(handle)),
            is_secondary: selected
                .filter(|_| self.sets_thickness())
                .and_then(|handle| self.studio.is_secondary(handle)),
            solid_colors: selected
                .filter(|_| self.sets_thickness())
                .and_then(|handle| self.studio.solid(handle))
                .filter(|(solid, _)| *solid > 0.0)
                .map(|(_, form)| {
                    let colors = [form.color, form.tip_color].map(light);
                    let colors = self.in_clay([Stuff::Claw, Stuff::ClawTip], colors);
                    colors.map(|color| flesh_kernel::shown(color).to_array())
                }),
            gap_color: selected
                .filter(|_| self.sets_thickness())
                .and_then(|handle| self.studio.solid(handle))
                .filter(|(solid, form)| *solid > 0.0 && form.seat > 0.0)
                .map(|(_, form)| {
                    let [color] = self.in_clay([Stuff::Flesh], [light(form.seat_color)]);
                    flesh_kernel::shown(color).to_array()
                }),
            bone: selected.and_then(|handle| self.studio.bone_dials(handle)),
            tone: selected
                .filter(|_| !self.sets_thickness())
                .map(|h| self.studio.tone(h)),
            crease: selected.and_then(|h| self.studio.crease(h, self.limb_in_hand().is_some())),
            wring: self.turned().and_then(|joint| self.studio.wring(joint)),
            fat: self.studio.fat(),
            jiggle: self.studio.jiggle(),
            squish: self.studio.squish(),
            tight: self.studio.tight(),
            fattens_spot: self.studio.fattens_spot(),
            stuffs: self.studio.stuffs(),
            sac: self.studio.picked_sac().cloned(),
            shapes_spot: self.studio.shapes_spot(),
            can_copy: self
                .to_copy()
                .is_some_and(|name| self.studio.can_copy_across(&name)),
            starts_limb: self.limb_in_hand().is_some(),
            picked_name: selected
                .filter(|_| self.tool == Tool::Select)
                .map(|handle| self.studio.handle_name(handle))
                .and_then(|name| Some(name.rsplit_once('.')?.0.to_owned())),
            is_one_piece: self.limb_in_hand().is_some()
                && selected.is_some_and(|handle| self.studio.is_tucked(handle)),
            has_whole_limb: self.tool == Tool::Select
                && selected.is_some_and(|handle| self.studio.whole_limb(handle).is_some()),
            can_row: self.tool == Tool::Select && self.studio.can_row(selected),
            can_split: self.tool == Tool::Select
                && selected.is_some_and(|handle| self.studio.can_cleave(handle)),
            pulls_row: self.studio.pulls_row(),
            limb_follows: self.limb_follows,
            has_pen: self.has_pen,
            brush: self.studio.brush(),
            pieces: match self.tool {
                Tool::Fan => self.studio.piece_names().map(str::to_owned).collect(),
                _ => Vec::new(),
            },
            piece: self.studio.piece().map(str::to_owned),
            linked: self.studio.linked().len(),
            starts_over: self.studio.starts_over(),
            to_match: self
                .studio
                .finished()
                .filter(|_| self.tool == Tool::Duplicate)
                .map(|limb| self.studio.others_like(limb).len()),
            is_linked: self
                .limb_in_hand()
                .is_some_and(|limb| self.studio.linked().contains(&limb)),
            can_link: match self.studio.group_limbs() {
                limbs if self.tool != Tool::Select || limbs.len() < 2 => 0,
                limbs => {
                    let linked = self.studio.linked();
                    let is_done = limbs.iter().all(|limb| linked.contains(limb));
                    if is_done { 0 } else { limbs.len() }
                }
            },
            like: self
                .limb_in_hand()
                .map_or(0, |limb| self.studio.limbs_like(limb).len()),
            alike: selected.map_or(0, |handle| self.studio.alike(handle)),
            can_keep: selected.is_some_and(|handle| self.studio.can_keep(handle)),
            muscles: self.studio.muscle_kind(),
            feature: self.studio.feature(),
            pupil: self.studio.tuned_eye().map(|eye| eye.pupil),
            is_socket: self.studio.tuned_eye().is_some_and(|eye| eye.is_socket),
            dressed: self.studio.dressed_limb(),
            hide_zone: self.studio.hide_zone(),
            is_hide_painted: self.studio.is_hide_painted(),
            hide_colors: (self.studio.hide_colors())
                .map(|colors| self.in_clay([Stuff::Scale, Stuff::Mark], colors)),
            mouth_colors: (self.studio.mouth_colors())
                .map(|colors| self.in_clay([Stuff::Mouth, Stuff::Tooth], colors)),
            ball: self.studio.tuned_eye().map(|eye| {
                (
                    eye.has_ball,
                    self.in_clay([Stuff::Iris, Stuff::Eye], [eye.iris, eye.white])
                        .map(|color| color.to_array()),
                )
            }),
            brushes: self.brushes(),
            masks: self.studio.masks(),
            girth: self.studio.girth(),
            picked_mask: self.studio.picked_mask(),
            mask_brush: self.studio.mask_brush(),
            tunes: self.tunes(),
            dials: match self.tunes() {
                Tunes::Row => self.studio.row_dials(),
                Tunes::Split => self.studio.split_dials(),
                Tunes::Strap => self.studio.strap_dials(),
                Tunes::Plate => self.studio.dials(),
                Tunes::String => self.studio.string_dials(),
                Tunes::Loose => self
                    .limb()
                    .map(|limb| self.loose_dial(limb))
                    .into_iter()
                    .collect(),
                Tunes::Fan => self.studio.fan_dials(),
                Tunes::Eye => self.studio.eye_dials(),
                Tunes::Skin => self.studio.hide_dials(),
                Tunes::Mouth => self.studio.mouth_dials(),
                Tunes::Lock => self.studio.lock_dials(),
                Tunes::Web => self.studio.web_dials(),
                Tunes::Limb => {
                    let whole = self.limb_in_hand();
                    let whole = whole.map(|first| self.studio.whole_limb_dials(first));
                    let mut dials: Vec<_> = whole.into_iter().flatten().collect();
                    if let Some(joint) = selected {
                        dials.extend(self.studio.limb_dials(joint));
                    }
                    dials
                }
                Tunes::Shape => self.studio.shape_dials(),
                Tunes::Nothing => Vec::new(),
            },
            sliders: self.studio.sliders(),
            layer: self.studio.layer_in_hand(),
            why_not_on_layer: self.studio.why_not_on_layer(),
            expressions: self.studio.expressions(),
            can_express: self.studio.can_express(),
            shaped: self.studio.shaped().cloned(),
            pulls_skin: self.studio.pulls_skin(),
            eyes_together: self
                .studio
                .has_many_eyes()
                .then_some(self.studio.eyes_together()),
            has_tug: self.studio.picked_tug().is_some(),
            height: self
                .tall
                .filter(|_| self.studio.can_save())
                .map(|tall| f64::from(tall) * f64::from(self.studio.scale())),
            unit: self.studio.unit(),
            scale: self.studio.scale(),
            can_make_sliders: self.studio.can_save(),
            shaping: self
                .studio
                .is_shaping()
                .then(|| self.studio.shaped_slider()),
            naming: self.naming.as_deref(),
            records: self.travel.marks(),
            asks_why: self.travel.why(),
            form: self.forms,
            notices: &self.notices,
            message: match &self.message {
                Some((text, _)) => Some(text),
                None if self.working.is_some() => self.working.as_deref(),
                None if self.studio.is_unveiling() => Some("Bringing your sculpting back..."),
                None if self.studio.is_catching_up() => {
                    Some("Redoing what you sculpted on top of that...")
                }
                None => None,
            },
            doomed: self.doomed.iter().map(pixels).collect(),
            cursor: self.pointer,
            searches: self.searches,
            print: self.asks_to_print.then_some(self.print),
            order: self.asks_to_export.then_some(self.order),
            stays_behind: (self.asks_to_export && !self.order.for_unreal)
                .then(|| export::left_behind(self.studio.strokes()))
                .flatten(),
            recent: &self.recent,
            choices: self.choices.as_deref().filter(|_| self.crashed.is_empty()),
            prefabs: &self.prefabs,
            can_go_back: !self.is_bare,
            opening: self.opening_shown(),
        }
    }

    /// Nothing while there is no creature.
    pub(super) fn name(&self) -> &str {
        if self.is_bare {
            return "";
        }
        let stem = self.path.as_ref().and_then(|path| path.file_stem());
        stem.map_or("Demo arm", |stem| stem.to_str().unwrap_or("?"))
    }

    /// The version, and what exactly it was built from.
    pub fn version(&self) -> String {
        let version = env!("CARGO_PKG_VERSION");
        match &self.travel.build {
            build if build.is_empty() => version.into(),
            build => format!("{version} ({build})"),
        }
    }

    /// What stands in the title bar: the program, what it was built from, and the file.
    pub fn title(&self) -> String {
        if self.is_bare {
            return format!("Flesh Carver {}", self.version());
        }
        let file = match &self.path {
            Some(path) if self.studio.can_save() && !self.is_new => path
                .file_name()
                .map_or_else(|| "?".into(), |name| name.to_string_lossy()),
            _ => format!("{}, no file yet", self.name()).into(),
        };
        format!("Flesh Carver {} \u{b7} {file}", self.version())
    }
}
