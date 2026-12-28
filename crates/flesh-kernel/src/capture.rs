//! The names that face capture and other programs know expressions by.

/// The 52 shapes that ARKit tells apart, which most programs have taken over. An artist only
/// has to make one of those with two sides, because each side comes out by itself.
///
/// Every entry has the name, whether it has two sides, and what a person does then.
pub const CAPTURED: [(&str, bool, &str); 34] = [
    ("eyeBlink", true, "The eyes shut"),
    ("eyeWide", true, "The eyes open wider than at rest"),
    ("eyeSquint", true, "The lower lids come up"),
    ("eyeLookUp", true, "The eyes look up"),
    ("eyeLookDown", true, "The eyes look down"),
    ("eyeLookIn", true, "The eyes look toward the nose"),
    ("eyeLookOut", true, "The eyes look away from the nose"),
    ("browInnerUp", false, "The brows go up in the middle"),
    ("browOuterUp", true, "The brows go up outside"),
    ("browDown", true, "The brows come down"),
    ("noseSneer", true, "The nose wrinkles, for a snarl"),
    ("cheekSquint", true, "The cheeks come up under the eyes"),
    ("cheekPuff", false, "The cheeks fill with air"),
    ("jawOpen", false, "The jaw drops"),
    ("jawForward", false, "The lower jaw comes out"),
    ("jawLeft", false, "The lower jaw goes left"),
    ("jawRight", false, "The lower jaw goes right"),
    (
        "mouthClose",
        false,
        "The lips stay shut while the jaw drops",
    ),
    ("mouthSmile", true, "The corners of the mouth go up"),
    ("mouthFrown", true, "The corners of the mouth go down"),
    ("mouthUpperUp", true, "The upper lip comes up off the teeth"),
    (
        "mouthLowerDown",
        true,
        "The lower lip comes down off the teeth",
    ),
    ("mouthFunnel", false, "The lips make an O"),
    ("mouthPucker", false, "The lips come forward for a kiss"),
    ("mouthStretch", true, "The corners of the mouth pull back"),
    ("mouthDimple", true, "The corners of the mouth press in"),
    ("mouthPress", true, "The lips press together"),
    ("mouthLeft", false, "The lips go left"),
    ("mouthRight", false, "The lips go right"),
    ("mouthRollUpper", false, "The upper lip rolls in"),
    ("mouthRollLower", false, "The lower lip rolls in"),
    ("mouthShrugUpper", false, "The upper lip pushes up"),
    ("mouthShrugLower", false, "The chin pushes the lower lip up"),
    ("tongueOut", false, "The tongue comes out"),
];
