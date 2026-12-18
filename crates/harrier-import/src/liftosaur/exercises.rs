//! Exercise names for the Liftosaur JSON export, which names an exercise by
//! id and equipment. They are built the way Liftosaur's own CSV export
//! writes them (its `Exercise_fullName`), so both exports name an exercise
//! alike: the exercise's name, then ", <Equipment>" when the equipment is
//! not the exercise's default, or always for a custom exercise.

/// Liftosaur's built-in exercises: id, name and default equipment, from
/// `allExercisesList` in `src/models/exercise.ts` of
/// github.com/astashov/liftosaur. An id missing here is named from the id.
#[rustfmt::skip]
const BUILT_IN: &[(&str, &str, &str)] = &[
    ("abWheel", "Ab Wheel", "bodyweight"),
    ("arnoldPress", "Arnold Press", "dumbbell"),
    ("aroundTheWorld", "Around The World", "dumbbell"),
    ("backExtension", "Back Extension", "leverageMachine"),
    ("ballSlams", "Ball Slams", "medicineball"),
    ("battleRopes", "Battle Ropes", "bodyweight"),
    ("behindTheNeckPress", "Behind The Neck Press", "barbell"),
    ("benchDip", "Bench Dip", "bodyweight"),
    ("benchPress", "Bench Press", "barbell"),
    ("benchPressCloseGrip", "Bench Press Close Grip", "barbell"),
    ("benchPressWideGrip", "Bench Press Wide Grip", "barbell"),
    ("bentOverOneArmRow", "Bent Over One Arm Row", "dumbbell"),
    ("bentOverRow", "Bent Over Row", "barbell"),
    ("bicepCurl", "Bicep Curl", "dumbbell"),
    ("bicycleCrunch", "Bicycle Crunch", "bodyweight"),
    ("boxJump", "Box Jump", "bodyweight"),
    ("boxSquat", "Box Squat", "barbell"),
    ("bulgarianSplitSquat", "Bulgarian Split Squat", "dumbbell"),
    ("burpee", "Burpee", "bodyweight"),
    ("cableCrossover", "Cable Crossover", "cable"),
    ("cableCrunch", "Cable Crunch", "cable"),
    ("cableKickback", "Cable Kickback", "cable"),
    ("cablePullThrough", "Cable Pull Through", "cable"),
    ("cableTwist", "Cable Twist", "cable"),
    ("calfPressOnLegPress", "Calf Press on Leg Press", "leverageMachine"),
    ("calfPressOnSeatedLegPress", "Calf Press on Seated Leg Press", "leverageMachine"),
    ("chestDip", "Chest Dip", "bodyweight"),
    ("chestFly", "Chest Fly", "dumbbell"),
    ("chestPress", "Chest Press", "dumbbell"),
    ("chestSupportedRow", "Chest-Supported Row", "barbell"),
    ("chinUp", "Chin Up", "bodyweight"),
    ("clean", "Clean", "barbell"),
    ("cleanandJerk", "Clean and Jerk", "barbell"),
    ("concentrationCurl", "Concentration Curl", "dumbbell"),
    ("crossBodyCrunch", "Cross Body Crunch", "bodyweight"),
    ("crunch", "Crunch", "bodyweight"),
    ("cycling", "Cycling", "bodyweight"),
    ("deadlift", "Deadlift", "barbell"),
    ("deadliftHighPull", "Deadlift High Pull", "barbell"),
    ("declineBenchPress", "Decline Bench Press", "barbell"),
    ("declineCrunch", "Decline Crunch", "bodyweight"),
    ("deficitDeadlift", "Deficit Deadlift", "barbell"),
    ("ellipticalMachine", "Elliptical Machine", "leverageMachine"),
    ("facePull", "Face Pull", "band"),
    ("flatKneeRaise", "Flat Knee Raise", "bodyweight"),
    ("flatLegRaise", "Flat Leg Raise", "bodyweight"),
    ("frontRaise", "Front Raise", "dumbbell"),
    ("frontSquat", "Front Squat", "barbell"),
    ("gobletSquat", "Goblet Squat", "dumbbell"),
    ("goodMorning", "Good Morning", "barbell"),
    ("gluteBridge", "Glute Bridge", "dumbbell"),
    ("gluteBridgeMarch", "Glute Bridge March", "bodyweight"),
    ("gluteKickback", "Glute Kickback", "cable"),
    ("hackSquat", "Hack Squat", "barbell"),
    ("hammerCurl", "Hammer Curl", "dumbbell"),
    ("handstandPushUp", "Handstand Push Up", "bodyweight"),
    ("hangClean", "Hang Clean", "barbell"),
    ("hangSnatch", "Hang Snatch", "barbell"),
    ("hangingLegRaise", "Hanging Leg Raise", "bodyweight"),
    ("highKneeSkips", "High Knee Skips", "bodyweight"),
    ("highRow", "High Row", "leverageMachine"),
    ("hipAbductor", "Hip Abductor", "leverageMachine"),
    ("hipAdductor", "Hip Adductor", "leverageMachine"),
    ("hipThrust", "Hip Thrust", "barbell"),
    ("inclineBenchPress", "Incline Bench Press", "barbell"),
    ("inclineBenchPressWideGrip", "Incline Bench Press Wide Grip", "barbell"),
    ("inclineChestFly", "Incline Chest Fly", "dumbbell"),
    ("inclineChestPress", "Incline Chest Press", "dumbbell"),
    ("inclineCurl", "Incline Curl", "dumbbell"),
    ("inclineRow", "Incline Row", "dumbbell"),
    ("invertedRow", "Inverted Row", "bodyweight"),
    ("isoLateralChestPress", "Iso-Lateral Chest Press", "dumbbell"),
    ("isoLateralRow", "Iso-Lateral Row", "dumbbell"),
    ("jackknifeSitUp", "Jackknife Sit Up", "bodyweight"),
    ("jumpRope", "Jump Rope", "bodyweight"),
    ("jumpSquat", "Jump Squat", "barbell"),
    ("jumpingJack", "Jumping Jack", ""),
    ("kettlebellSwing", "Kettlebell Swing", "kettlebell"),
    ("kettlebellTurkishGetUp", "Kettlebell Turkish Get Up", "kettlebell"),
    ("kippingPullUp", "Kipping Pull Up", "bodyweight"),
    ("kneeRaise", "Knee Raise", "bodyweight"),
    ("kneelingPulldown", "Kneeling Pulldown", "band"),
    ("kneestoElbows", "Knees to Elbows", "bodyweight"),
    ("latPulldown", "Lat Pulldown", "cable"),
    ("lateralBoxJump", "Lateral Box Jump", ""),
    ("lateralRaise", "Lateral Raise", "dumbbell"),
    ("legsUpBenchPress", "Legs Up Bench Press", "barbell"),
    ("legCurl", "Leg Curl", "leverageMachine"),
    ("legExtension", "Leg Extension", "leverageMachine"),
    ("legPress", "Leg Press", "leverageMachine"),
    ("lunge", "Lunge", "barbell"),
    ("lyingBicepCurl", "Lying Bicep Curl", "dumbbell"),
    ("lyingLegCurl", "Lying Leg Curl", "leverageMachine"),
    ("mountainClimber", "Mountain Climber", "bodyweight"),
    ("muscleUp", "Muscle Up", "bodyweight"),
    ("obliqueCrunch", "Oblique Crunch", "bodyweight"),
    ("overheadPress", "Overhead Press", "barbell"),
    ("overheadSquat", "Overhead Squat", "barbell"),
    ("pecDeck", "Pec Deck", "leverageMachine"),
    ("pendlayRow", "Pendlay Row", "barbell"),
    ("pistolSquat", "Pistol Squat", "bodyweight"),
    ("plank", "Plank", "bodyweight"),
    ("powerClean", "Power Clean", "barbell"),
    ("powerSnatch", "Power Snatch", "barbell"),
    ("preacherCurl", "Preacher Curl", "dumbbell"),
    ("pressUnder", "Press Under", "barbell"),
    ("pullUp", "Pull Up", "bodyweight"),
    ("pullover", "Pullover", "dumbbell"),
    ("pushPress", "Push Press", "kettlebell"),
    ("pushUp", "Push Up", "bodyweight"),
    ("reverseCrunch", "Reverse Crunch", "bodyweight"),
    ("reverseCurl", "Reverse Curl", "dumbbell"),
    ("reverseFly", "Reverse Fly", "dumbbell"),
    ("reverseGripConcentrationCurl", "Reverse Grip Concentration Curl", "dumbbell"),
    ("reversePlank", "Reverse Plank", "bodyweight"),
    ("reverseLatPulldown", "Reverse Lat Pulldown", "cable"),
    ("reverseLunge", "Reverse Lunge", "dumbbell"),
    ("reverseWristCurl", "Reverse Wrist Curl", "barbell"),
    ("romanianDeadlift", "Romanian Deadlift", "dumbbell"),
    ("reverseHyperextension", "Reverse Hyperextension", "band"),
    ("rowing", "Rowing", "bodyweight"),
    ("russianTwist", "Russian Twist", "bodyweight"),
    ("safetySquatBarSquat", "Safety Squat Bar Squat", "barbell"),
    ("seatedCalfRaise", "Seated Calf Raise", "barbell"),
    ("seatedFrontRaise", "Seated Front Raise", "dumbbell"),
    ("seatedLegCurl", "Seated Leg Curl", "leverageMachine"),
    ("seatedLegPress", "Seated Leg Press", "leverageMachine"),
    ("seatedOverheadPress", "Seated Overhead Press", "barbell"),
    ("seatedPalmsUpWristCurl", "Seated Palms Up Wrist Curl", "dumbbell"),
    ("seatedRow", "Seated Row", "cable"),
    ("seatedWideGripRow", "Seated Wide Grip Row", "cable"),
    ("shoulderPress", "Shoulder Press", "dumbbell"),
    ("shoulderPressParallelGrip", "Shoulder Press Parallel Grip", "dumbbell"),
    ("shrug", "Shrug", "dumbbell"),
    ("sideBend", "Side Bend", "dumbbell"),
    ("sideCrunch", "Side Crunch", "bodyweight"),
    ("sideHipAbductor", "Side Hip Abductor", "bodyweight"),
    ("sideLyingClam", "Side Lying Clam", "bodyweight"),
    ("sidePlank", "Side Plank", "bodyweight"),
    ("singleLegBridge", "Single Leg Bridge", "bodyweight"),
    ("singleLegCalfRaise", "Single Leg Calf Raise", "barbell"),
    ("singleLegDeadlift", "Single Leg Deadlift", "dumbbell"),
    ("singleLegGluteBridgeBench", "Single Leg Glute Bridge On Bench", "bodyweight"),
    ("singleLegGluteBridgeStraight", "Single Leg Glute Bridge Straight Leg", "bodyweight"),
    ("singleLegGluteBridgeBentKnee", "Single Leg Glute Bridge Bent Knee", "bodyweight"),
    ("singleLegHipThrust", "Single Leg Hip Thrust", "bodyweight"),
    ("sissySquat", "Sissy Squat", "bodyweight"),
    ("sitUp", "Sit Up", "bodyweight"),
    ("skullcrusher", "Skullcrusher", "ezbar"),
    ("slingShotBenchPress", "Sling Shot Bench Press", "barbell"),
    ("snatch", "Snatch", "dumbbell"),
    ("snatchPull", "Snatch Pull", "barbell"),
    ("splitSquat", "Split Squat", "dumbbell"),
    ("splitJerk", "Split Jerk", "barbell"),
    ("squat", "Squat", "barbell"),
    ("squatRow", "Squat Row", "band"),
    ("standingCalfRaise", "Standing Calf Raise", "dumbbell"),
    ("standingRow", "Standing Row", "cable"),
    ("standingRowCloseGrip", "Standing Row Close Grip", "cable"),
    ("standingRowRearDeltWithRope", "Standing Row Rear Delt With Rope", "cable"),
    ("standingRowRearHorizontalDeltWithRope", "Standing Row Rear Delt, Horizontal, With Rope", "cable"),
    ("standingRowVBar", "Standing Row V-Bar", "cable"),
    ("stepUp", "Step up", "dumbbell"),
    ("stiffLegDeadlift", "Stiff Leg Deadlift", "barbell"),
    ("straightLegDeadlift", "Straight Leg Deadlift", "barbell"),
    ("sumoDeadlift", "Sumo Deadlift", "barbell"),
    ("sumoDeadliftHighPull", "Sumo Deadlift High Pull", "barbell"),
    ("superman", "Superman", "bodyweight"),
    ("tBarRow", "T Bar Row", "leverageMachine"),
    ("thruster", "Thruster", "barbell"),
    ("toesToBar", "Toes To Bar", "bodyweight"),
    ("torsoRotation", "Torso Rotation", "bodyweight"),
    ("trapBarDeadlift", "Trap Bar Deadlift", "trapbar"),
    ("tricepsDip", "Triceps Dip", "bodyweight"),
    ("tricepsExtension", "Triceps Extension", "dumbbell"),
    ("tricepsPushdown", "Triceps Pushdown", "cable"),
    ("uprightRow", "Upright Row", "dumbbell"),
    ("vUp", "V Up", "bodyweight"),
    ("widePullUp", "Wide Pull Up", "bodyweight"),
    ("wristCurl", "Wrist Curl", "barbell"),
    ("wristRoller", "Wrist Roller", "bodyweight"),
    ("zercherSquat", "Zercher Squat", "barbell"),
    ("wallPushup", "Wall Push Up", "bodyweight"),
    ("inclinePushup", "Incline Push Up", "bodyweight"),
    ("kneePushup", "Knee Push Up", "bodyweight"),
    ("diamondPushup", "Diamond Push Up", "bodyweight"),
    ("pseudoPlanchePushup", "Pseudo Planche Push Up", "bodyweight"),
    ("pikePushup", "Pike Push Up", "bodyweight"),
    ("ringDip", "Ring Dip", "bodyweight"),
    ("negativeDip", "Negative Dip", "bodyweight"),
    ("verticalRow", "Vertical Row", "bodyweight"),
    ("wideRow", "Wide Row", "bodyweight"),
    ("ringRow", "Ring Row", "bodyweight"),
    ("tuckFrontLeverRow", "Tuck Front Lever Row", "bodyweight"),
    ("frontLeverRow", "Front Lever Row", "bodyweight"),
    ("scapularPullUp", "Scapular Pull Up", "bodyweight"),
    ("deadHang", "Dead Hang", "bodyweight"),
    ("negativePullup", "Negative Pull Up", "bodyweight"),
    ("assistedSquat", "Assisted Squat", "bodyweight"),
    ("shrimpSquat", "Shrimp Squat", "bodyweight"),
    ("nordicCurl", "Nordic Curl", "bodyweight"),
    ("handstand", "Handstand", "bodyweight"),
    ("wallHandstand", "Wall Handstand", "bodyweight"),
    ("crowPose", "Crow Pose", "bodyweight"),
    ("dragonFlag", "Dragon Flag", "bodyweight"),
    ("copenhagenPlank", "Copenhagen Plank", "bodyweight"),
    ("hangingKneeRaise", "Hanging Knee Raise", "bodyweight"),
    ("archHang", "Arch Hang", "bodyweight"),
    ("supportHold", "Support Hold", "bodyweight"),
    ("pallofPress", "Pallof Press", "band"),
    ("renegadeRow", "Renegade Row", "dumbbell"),
    ("ringAbRollout", "Ring Ab Rollout", "bodyweight"),
    ("kneelingRingAbRollout", "Kneeling Ring Ab Rollout", "bodyweight"),
    ("archerPullUp", "Archer Pull Up", "bodyweight"),
    ("skinTheCat", "Skin the Cat", "bodyweight"),
    ("hollowBodyHold", "Hollow Body Hold", "bodyweight"),
    ("deadBug", "Dead Bug", "bodyweight"),
    ("shoulderPassThrough", "Shoulder Pass Through", "band"),
];

/// Liftosaur's built-in equipment ids and the names it shows for them.
const EQUIPMENT: &[(&str, &str)] = &[
    ("barbell", "Barbell"),
    ("cable", "Cable"),
    ("dumbbell", "Dumbbell"),
    ("smith", "Smith"),
    ("band", "Band"),
    ("kettlebell", "Kettlebell"),
    ("bodyweight", "Bodyweight"),
    ("leverageMachine", "Leverage Machine"),
    ("medicineball", "Medicine Ball"),
    ("ezbar", "EZ Bar"),
    ("trapbar", "Trap Bar"),
];

/// "benchPressCloseGrip" as "Bench Press Close Grip".
fn from_id(id: &str) -> String {
    let mut out = String::new();
    for (i, c) in id.chars().enumerate() {
        if i == 0 {
            out.extend(c.to_uppercase());
        } else {
            if c.is_uppercase() {
                out.push(' ');
            }
            out.push(c);
        }
    }
    out
}

/// The name of exercise `id` with `equipment`, where `custom` is the name
/// the user gave a custom exercise.
pub(super) fn full_name(id: &str, equipment: Option<&str>, custom: Option<&str>) -> String {
    let built_in = BUILT_IN.iter().find(|(i, _, _)| *i == id);
    let custom = custom.map(str::trim).filter(|n| !n.is_empty());
    let name = custom
        .map(str::to_string)
        .or_else(|| built_in.map(|(_, n, _)| n.to_string()))
        .unwrap_or_else(|| from_id(id));
    let suffix = equipment
        .filter(|e| custom.is_some() || built_in.is_none_or(|(_, _, d)| d != e))
        .and_then(|e| EQUIPMENT.iter().find(|(i, _)| *i == e))
        .map(|(_, n)| n);
    match suffix {
        Some(eq) => format!("{name}, {eq}"),
        None => name,
    }
}

/// Common names Liftosaur knows by another: (name, Liftosaur's).
const ALIASES: &[(&str, &str)] = &[
    ("back squat", "squat"),
    ("barbell back squat", "squat"),
    ("barbell row", "bent over row"),
    ("military press", "overhead press"),
    ("ohp", "overhead press"),
    ("rdl", "romanian deadlift"),
];

/// Words in front of a name that say its equipment, besides
/// Liftosaur's own equipment names.
const EQUIPMENT_WORDS: &[(&str, &str)] = &[
    ("machine", "leverageMachine"),
    ("smith machine", "smith"),
    ("ez barbell", "ezbar"),
    ("ez bar", "ezbar"),
];

/// Lower case, words only: "Pull-up" and "pull up" read alike.
fn key(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn built_in(name_key: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let k = ALIASES
        .iter()
        .find(|(a, _)| *a == name_key)
        .map_or(name_key, |(_, to)| to);
    BUILT_IN.iter().find(|(_, n, _)| key(n) == k)
}

fn equipment_id(word_key: &str) -> Option<&'static str> {
    EQUIPMENT
        .iter()
        .find(|(_, n)| key(n) == word_key)
        .map(|(id, _)| *id)
        .or_else(|| {
            EQUIPMENT_WORDS
                .iter()
                .find(|(w, _)| *w == word_key)
                .map(|(_, id)| *id)
        })
}

/// The name Liftosaur's program text uses for built-in exercise `name`:
/// "Bench Press", or "Bench Press, Dumbbell" for other equipment than the
/// exercise's default. Reads "Bench press", "Bench press, dumbbell" and
/// "Dumbbell bench press" alike. `None` for an exercise it does not know.
pub fn liftoscript_name(name: &str) -> Option<String> {
    let named = |(_, n, default): &(&str, &str, &str), eq: Option<&str>| match eq {
        Some(e) if e != *default => {
            let shown = EQUIPMENT.iter().find(|(i, _)| *i == e).map(|(_, s)| *s)?;
            Some(format!("{n}, {shown}"))
        }
        _ => Some(n.to_string()),
    };
    if let Some((base, eq)) = name.rsplit_once(',') {
        let e = equipment_id(&key(eq))?;
        return named(built_in(&key(base))?, Some(e));
    }
    let k = key(name);
    if let Some(b) = built_in(&k) {
        return named(b, None);
    }
    // "Dumbbell bench press": the equipment in front.
    let words: Vec<&str> = k.split(' ').collect();
    (1..words.len()).find_map(|i| {
        let e = equipment_id(&words[..i].join(" "))?;
        named(built_in(&words[i..].join(" "))?, Some(e))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_liftoscript_names() {
        assert_eq!(liftoscript_name("Back squat").as_deref(), Some("Squat"));
        assert_eq!(liftoscript_name("Pull-up").as_deref(), Some("Pull Up"));
        assert_eq!(
            liftoscript_name("Bench press, dumbbell").as_deref(),
            Some("Bench Press, Dumbbell")
        );
        assert_eq!(
            liftoscript_name("Dumbbell bench press").as_deref(),
            Some("Bench Press, Dumbbell")
        );
        assert_eq!(
            liftoscript_name("Barbell bench press").as_deref(),
            Some("Bench Press"),
            "the default equipment is left out"
        );
        assert_eq!(
            liftoscript_name("Machine leg press").as_deref(),
            Some("Leg Press")
        );
        assert_eq!(liftoscript_name("Zottman flip"), None);
        assert_eq!(liftoscript_name("Squat, spaceship"), None);
    }

    #[test]
    fn names_like_the_csv_export() {
        assert_eq!(full_name("squat", Some("barbell"), None), "Squat");
        assert_eq!(full_name("squat", None, None), "Squat");
        assert_eq!(
            full_name("benchPress", Some("dumbbell"), None),
            "Bench Press, Dumbbell"
        );
        assert_eq!(
            full_name("abc123", Some("cable"), Some("My Row")),
            "My Row, Cable"
        );
        assert_eq!(full_name("newLift", None, None), "New Lift");
        assert_eq!(
            full_name("squat", Some("gymRack42"), None),
            "Squat",
            "unknown equipment is left out"
        );
    }
}
