use serde::{Deserialize, Serialize};

use crate::PictureId;

/// Defines a set of characters, each with the name of its drawings, under which it is kept too.
macro_rules! set {
    ($(#[$about:meta])* $set:ident { $($character:ident = $name:literal,)* }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $set {
            $(#[serde(rename = $name)] $character,)*
        }

        impl $set {
            pub const ALL: &[Self] = &[$(Self::$character,)*];

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$character => $name,)*
                }
            }
        }
    };
}

set! {
    Person {
        Headphones = "headphones",
        Star = "star",
        Pencil = "pencil",
        Elder = "elder",
        Raincoat = "raincoat",
        Beanie = "beanie",
        StrawHat = "straw-hat",
        Suit = "suit",
        Goggles = "goggles",
        Curls = "curls",
        Headscarf = "headscarf",
        Chef = "chef",
        Hairband = "hairband",
        RedBeard = "red-beard",
        Witch = "witch",
        Astronaut = "astronaut",
        Captain = "captain",
        TwinTails = "twin-tails",
        Detective = "detective",
        Turban = "turban",
        Flower = "flower",
        Pearls = "pearls",
        Mohawk = "mohawk",
        Doctor = "doctor",
    }
}

set! {
    Animal {
        Cat = "cat",
        Fox = "fox",
        Owl = "owl",
        Rabbit = "rabbit",
        Bear = "bear",
        Panda = "panda",
        Shiba = "shiba",
        Tiger = "tiger",
        RedPanda = "red-panda",
        Deer = "deer",
        Penguin = "penguin",
        Frog = "frog",
        Lion = "lion",
        Koala = "koala",
        Wolf = "wolf",
        Monkey = "monkey",
        Raccoon = "raccoon",
        Chick = "chick",
        Hedgehog = "hedgehog",
        Sheep = "sheep",
        Dragon = "dragon",
        Axolotl = "axolotl",
        Hamster = "hamster",
        Elephant = "elephant",
    }
}

/// Somebody whom mia has drawn. Each has colours of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Character {
    Person(Person),
    Animal(Animal),
}

impl Character {
    /// People come first.
    pub fn all() -> impl Iterator<Item = Self> {
        let people = Person::ALL.iter().copied().map(Self::Person);
        people.chain(Animal::ALL.iter().copied().map(Self::Animal))
    }

    /// The name of its set.
    pub fn set(self) -> &'static str {
        match self {
            Self::Person(_) => "people",
            Self::Animal(_) => "animals",
        }
    }

    /// The name of its drawings within its set.
    pub fn name(self) -> &'static str {
        match self {
            Self::Person(person) => person.name(),
            Self::Animal(animal) => animal.name(),
        }
    }
}

/// The picture by which the user knows a bot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Portrait {
    Drawn(Character),
    /// A picture of the user's own.
    Own {
        picture: PictureId,
        /// Whose colours go with it. It also stands in for a picture that is gone.
        tones: Character,
    },
}

impl Portrait {
    /// The portrait of a new bot, given those of the others: `wanted` if nobody has it, or else
    /// the first person that nobody has. Animals follow when all people are taken, and only then
    /// does anybody get a portrait that another bot has.
    pub fn for_new_bot(wanted: Option<Character>, taken: &[Self]) -> Self {
        let bots_with = |character: &Character| {
            let portrait = Self::Drawn(*character);
            taken.iter().filter(|other| **other == portrait).count()
        };
        let free = wanted
            .into_iter()
            .chain(Character::all())
            .min_by_key(bots_with);
        Self::Drawn(free.expect("there are characters"))
    }

    /// Any character that nobody has, or any other than this one if there is none. `dice` is any
    /// number.
    pub fn another(self, dice: u128, taken: &[Self]) -> Self {
        let others: Vec<_> = Character::all()
            .map(Self::Drawn)
            .filter(|other| *other != self)
            .collect();
        let free: Vec<_> = others.iter().filter(|it| !taken.contains(it)).collect();
        let nth = |count: usize| (dice % count as u128) as usize;
        match free.len() {
            0 => others[nth(others.len())],
            count => *free[nth(count)],
        }
    }

    /// The picture of the user's own, if it is one.
    pub fn picture(self) -> Option<PictureId> {
        match self {
            Self::Drawn(_) => None,
            Self::Own { picture, .. } => Some(picture),
        }
    }

    /// Whose colours the bot has.
    pub fn tones(self) -> Character {
        match self {
            Self::Drawn(character) => character,
            Self::Own { tones, .. } => tones,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::json;
    use uuid::Uuid;

    use super::*;

    fn joining(count: usize) -> Vec<Portrait> {
        let mut portraits = Vec::new();
        for _ in 0..count {
            portraits.push(Portrait::for_new_bot(None, &portraits));
        }
        portraits
    }

    #[test]
    fn there_are_two_sets_of_twenty_four_and_no_two_have_the_same_name() {
        assert_eq!((Person::ALL.len(), Animal::ALL.len()), (24, 24));
        let names: HashSet<_> = Character::all().map(Character::name).collect();
        assert_eq!(names.len(), 48);
    }

    #[test]
    fn new_bots_are_people_until_all_are_taken_and_nobody_shares_until_everybody_is() {
        let portraits = joining(49);
        let is_person = |it: &Portrait| matches!(it, Portrait::Drawn(Character::Person(_)));
        assert!(portraits[..24].iter().all(is_person));
        assert!(!portraits[24..48].iter().any(is_person));
        assert_eq!(portraits[..48].iter().collect::<HashSet<_>>().len(), 48);
        assert_eq!(portraits[48], portraits[0]);
    }

    #[test]
    fn a_portrait_that_became_free_is_given_again() {
        let mut portraits = joining(5);
        let left = portraits.remove(2);
        assert_eq!(Portrait::for_new_bot(None, &portraits), left);
    }

    #[test]
    fn a_new_bot_gets_whom_it_wants_unless_another_has_it() {
        let fox = Character::Animal(Animal::Fox);
        let first = Portrait::for_new_bot(Some(fox), &[]);
        assert_eq!(first, Portrait::Drawn(fox));
        let second = Portrait::for_new_bot(Some(fox), &[first]);
        assert_eq!(second, joining(1)[0]);
    }

    #[test]
    fn chance_picks_anybody_who_is_free_and_never_the_same_again() {
        let mut taken = joining(3);
        let mine = taken[0];
        let picked = |taken: &[Portrait]| -> HashSet<_> {
            (0..96).map(|dice| mine.another(dice, taken)).collect()
        };
        assert_eq!(picked(&taken).len(), 45);
        assert!(taken.iter().all(|it| !picked(&taken).contains(it)));
        // When everybody has a bot, somebody gets a second one.
        taken = joining(48);
        assert_eq!(picked(&taken).len(), 47);
        assert!(!picked(&taken).contains(&mine));
    }

    #[test]
    fn a_picture_of_the_users_own_has_the_colours_of_a_character() {
        let portrait = Portrait::Own {
            picture: Uuid::from_u128(1).into(),
            tones: Character::Animal(Animal::RedPanda),
        };
        let tones = portrait.tones();
        assert_eq!((tones.set(), tones.name()), ("animals", "red-panda"));
        assert_eq!(portrait.picture(), Some(Uuid::from_u128(1).into()));
        assert_eq!(Portrait::Drawn(tones).picture(), None);
        let kept = json!({ "Own": {
            "picture": Uuid::from_u128(1),
            "tones": { "Animal": "red-panda" },
        } });
        assert_eq!(serde_json::to_value(portrait).unwrap(), kept);
        assert_eq!(serde_json::from_value::<Portrait>(kept).unwrap(), portrait);
    }
}
