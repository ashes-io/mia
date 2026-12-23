use serde::{Deserialize, Serialize};

/// What the user knows a bot by: an animal head with a shape and a hue.
/// A bot is given one when it is created and keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Face {
    pub shape: Shape,
    pub hue: Hue,
}

/// How the head's ears are formed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Shape {
    #[default]
    Pointed,
    Round,
    Tall,
    Folded,
}

impl Shape {
    pub const ALL: [Self; 4] = [Self::Pointed, Self::Round, Self::Tall, Self::Folded];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hue {
    #[default]
    Celadon,
    Amber,
    Periwinkle,
    Lilac,
    Moss,
    Lagoon,
    Sand,
    Pebble,
}

impl Hue {
    pub const ALL: [Self; 8] = [
        Self::Celadon,
        Self::Amber,
        Self::Periwinkle,
        Self::Lilac,
        Self::Moss,
        Self::Lagoon,
        Self::Sand,
        Self::Pebble,
    ];
}

impl Face {
    /// The face of a new bot, given those the existing bots have.
    ///
    /// Nobody shares a face until all are used, and the first eight bots all differ in hue.
    pub fn for_new_bot(taken: &[Face]) -> Self {
        let every_face = (0..Shape::ALL.len()).flat_map(|round| {
            Hue::ALL
                .into_iter()
                .enumerate()
                .map(move |(nth, hue)| Face {
                    shape: Shape::ALL[(nth + round) % Shape::ALL.len()],
                    hue,
                })
        });
        every_face
            .min_by_key(|face| taken.iter().filter(|other| *other == face).count())
            .expect("there are shapes and hues")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn faces(count: usize) -> Vec<Face> {
        let mut faces = Vec::new();
        for _ in 0..count {
            faces.push(Face::for_new_bot(&faces));
        }
        faces
    }

    #[test]
    fn no_two_bots_share_a_face_until_all_thirty_two_are_used() {
        let faces = faces(32);
        assert_eq!(faces.iter().collect::<HashSet<_>>().len(), 32);
    }

    #[test]
    fn the_first_bots_differ_in_hue_and_neighbours_in_shape() {
        let faces = faces(8);
        assert_eq!(faces.iter().map(|f| f.hue).collect::<HashSet<_>>().len(), 8);
        assert!(faces.windows(2).all(|pair| pair[0].shape != pair[1].shape));
    }

    #[test]
    fn a_face_that_became_free_is_given_before_any_repeats() {
        let mut taken = faces(32);
        let freed = taken.remove(13);
        assert_eq!(Face::for_new_bot(&taken), freed);
    }

    #[test]
    fn once_all_are_used_the_least_used_face_comes_next() {
        let mut taken = faces(32);
        let twice = Face::for_new_bot(&taken);
        taken.push(twice);
        assert_ne!(Face::for_new_bot(&taken), twice);
        assert_eq!(faces(64)[..32], faces(64)[32..]);
    }
}
