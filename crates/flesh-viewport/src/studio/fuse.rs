use flesh_kernel::Meeting;

use super::{Change, Studio};
use crate::OrbitCamera;

impl Studio {
    /// Where limbs run into each other, melted or not.
    pub fn meetings(&self) -> Vec<Meeting> {
        self.flesh().meetings()
    }

    /// The one whose mark is within `reach` of a place in the view.
    pub fn meeting_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<Meeting> {
        let away = |meeting: &Meeting| {
            let [x, y] = camera.locate(meeting.at);
            (x - at[0]).hypot(y - at[1])
        };
        let near = self.meetings().into_iter();
        near.filter(|meeting| away(meeting) < reach)
            .min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// Melts two limbs together wherever they meet, or lets them come apart if they are
    /// fused already. Returns false if the creature's file inherits that they are.
    pub fn toggle_fuse(&mut self, meeting: &Meeting) -> bool {
        let [a, b] = &meeting.limbs;
        let fuses = !meeting.is_fused;
        let before = self.body();
        let twin = self.armature.twin_fuse([a, b]).filter(|_| self.mirror);
        if let Some(document) = &mut self.document {
            if !document.set_fused(a, b, fuses) {
                document.cancel();
                return false;
            }
            if let Some([a, b]) = &twin {
                document.also(|document| document.set_fused(a, b, fuses));
            }
            document.release();
        }
        for [a, b] in [Some([a.clone(), b.clone()]), twin].into_iter().flatten() {
            self.armature.set_fused(&a, &b, fuses);
        }
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
        self.repose();
        true
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use flesh_creature::Document;

    use super::*;

    const HUG: &str = "\
creature hug {
  anatomy {
    bone body {
      points   = [(0, 0, 0), (0, 0.5, 0)]
      radius   = 0.15
      softness = 0.05
    }
    bone arm_left {
      parent   = body.points[1]
      points   = [(0.14, 0, 0), (0.18, -0.25, 0), (0.14, -0.5, 0)]
      radius   = 0.06
      softness = 0.04
    }
    bone arm_right {
      parent   = body.points[1]
      points   = [(-0.14, 0, 0), (-0.18, -0.25, 0), (-0.14, -0.5, 0)]
      radius   = 0.06
      softness = 0.04
    }
  }
}
";

    fn reopen(path: &Path) -> Studio {
        Studio::open(Document::open(path).unwrap()).unwrap()
    }

    #[test]
    fn arms_fuse_with_the_body_on_both_sides_and_let_go() {
        let folder = std::env::temp_dir().join(format!("flesh-fuse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("hug.flesh");
        std::fs::write(&path, HUG).unwrap();
        let mut studio = reopen(&path);
        studio.set_mirror(true);
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());

        let meetings = studio.meetings();
        assert_eq!(meetings.len(), 2, "{meetings:?}");
        assert!(meetings.iter().all(|meeting| !meeting.is_fused));
        let at = camera.locate(meetings[0].at);
        assert!(studio.meeting_near(&camera, [9.0, 9.0], 0.02).is_none());
        let meeting = studio.meeting_near(&camera, at, 0.02).unwrap();
        assert_eq!(meeting, meetings[0]);

        // Both marks stay, to let go of them again.
        assert!(studio.toggle_fuse(&meeting));
        let fused = studio.meetings();
        assert_eq!(fused.len(), 2);
        assert!(fused.iter().all(|meeting| meeting.is_fused));
        studio.save().unwrap();
        assert_eq!(reopen(&path).meetings(), fused);

        // Cutting an arm off leaves nothing about it behind.
        let shoulder = studio.handle_named("arm_left.0").unwrap();
        assert!(studio.delete(shoulder));
        assert!(!studio.contents().unwrap()[0].contains("fuse"));
        studio.undo();
        assert_eq!(studio.meetings(), fused);

        studio.undo();
        assert_eq!(studio.meetings(), meetings);
        assert_eq!(studio.contents().unwrap()[0], HUG);
        studio.redo();
        assert!(studio.toggle_fuse(&fused[1]));
        assert_eq!(studio.meetings(), meetings);
        assert_eq!(studio.contents().unwrap()[0], HUG);

        // One side alone.
        studio.set_mirror(false);
        assert!(studio.toggle_fuse(&meetings[0]));
        let fused = studio.meetings().into_iter();
        assert_eq!(fused.filter(|meeting| meeting.is_fused).count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
