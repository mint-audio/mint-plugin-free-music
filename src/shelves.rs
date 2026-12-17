//! What Home shows: albums that were picked by hand. `ia:` is an item of the Internet Archive, `oa:`
//! an album of Open Audio. Those that a server may not use are left out when it asks.

use crate::entry::Kind;

pub struct Shelf {
    pub kind: Kind,
    pub id: &'static str,
    pub name: &'static str,
    pub picks: &'static [&'static str],
}

pub const SHELVES: [Shelf; 7] = [
    Shelf { kind: Kind::Song, id: "start", name: "Free songs to start with", picks: BANDS },
    Shelf { kind: Kind::Album, id: "bands", name: "Bands and songwriters", picks: BANDS },
    Shelf { kind: Kind::Album, id: "beats", name: "Beats and electronics", picks: BEATS },
    Shelf { kind: Kind::Album, id: "quiet", name: "Quiet hours", picks: QUIET },
    Shelf { kind: Kind::Album, id: "roots", name: "Jazz, blues and folk", picks: ROOTS },
    Shelf { kind: Kind::Album, id: "classical", name: "Classical", picks: CLASSICAL },
    Shelf { kind: Kind::Artist, id: "artists", name: "Artists who share their music", picks: ARTISTS },
];

const BANDS: &[&str] = &[
    "ia:jamendo-158415", "oa:1389", "ia:jamendo-176504", "ia:jamendo-136372", "oa:7837", "ia:jamendo-117439", "ia:jamendo-171527",
    "oa:5449", "ia:badpanda049", "ia:jamendo-162250", "ia:jamendo-165225", "oa:4865", "ia:jamendo-117853", "ia:jamendo-112820",
    "oa:4174", "ia:jamendo-110422", "ia:12rec.054", "ia:jamendo-155946", "oa:7824", "ia:jamendo-192137", "ia:jamendo-110759",
    "ia:EntertainmentForTheBraindead-Roadkillaaahh.009", "oa:2533", "ia:jamendo-151942", "ia:SCL129", "ia:jamendo-117502",
    "ia:jamendo-185422", "oa:1556", "ia:jamendo-144705", "ia:jamendo-159858", "ia:jamendo-121486", "ia:yesno-042",
];

const BEATS: &[&str] = &[
    "ia:jamendo-109465", "ia:nore008", "oa:5393", "ia:jamendo-120936", "ia:foot018", "oa:3914", "ia:jamendo-127400", "ia:jamendo-116452",
    "ia:BSOG0076", "oa:21713", "ia:jamendo-125504", "ia:foot090", "oa:1562", "ia:USR-007", "ia:jamendo-109435", "ia:USR-019",
    "ia:BSOG0082", "oa:6406", "ia:foot149", "ia:jamendo-148689", "ia:BSOG0075", "oa:4338", "ia:toulp1", "ia:jamendo-110292",
];

const QUIET: &[&str] = &[
    "oa:2539", "ia:jamendo-122870", "oa:18414", "ia:jamendo-118840", "ia:jamendo-187869", "oa:2598", "ia:mt008", "ia:mt021",
    "ia:jamendo-110757", "oa:1842", "ia:jamendo-462675", "ia:12rec.036", "oa:4248", "ia:jamendo-175965", "ia:BSOG0045", "oa:18420",
    "ia:jamendo-188988", "ia:WM056", "oa:4331", "ia:jamendo-180180", "ia:headphonica.hpcd098", "ia:jamendo-135698", "ia:badpanda020",
];

const ROOTS: &[&str] = &[
    "ia:jamendo-118676", "oa:3869", "ia:jamendo-602837", "oa:2326", "ia:jamendo-145227", "ia:badpanda009", "oa:4145", "ia:jamendo-141972",
    "ia:jamendo-148894", "oa:4794", "ia:jamendo-141952", "ia:jamendo-150266", "ia:kzz003", "oa:1238", "ia:jamendo-112591", "ia:jamendo-163956",
    "oa:5718", "ia:MIXG032", "ia:jamendo-164577", "ia:jamendo-143955", "ia:headphonica.hpcd096", "ia:jamendo-139964",
];

const CLASSICAL: &[&str] = &[
    "ia:jamendo-113109",
    "ia:MusopenCollectionAsFlac/Greig_PeerGynt",
    "ia:musopen-chopin",
    "ia:MusopenCollectionAsFlac/Mozart_SymphonyNo.40inGMinor",
    "ia:MusopenCollectionAsFlac/Smetana_Vltava",
    "ia:MusopenCollectionAsFlac/Beethoven_SymphonyNo.3Eroica",
    "ia:MusopenCollectionAsFlac/Dvorak_StringQuartetNo.12inFMajorOp.96",
    "ia:MusopenCollectionAsFlac/Brahms_SymphonyNo.3inFMajor",
    "ia:MusopenCollectionAsFlac/Mendelssohn_Hebrides",
    "ia:MusopenCollectionAsFlac/Schubert_SonataInAMajorD.664",
    "ia:jamendo-170782",
    "ia:MusopenCollectionAsFlac/Tchaikovsky_SymphonyPathetique",
    "ia:MusopenCollectionAsFlac/Borodin_InTheSteppesOfCentralAsia",
    "ia:MusopenCollectionAsFlac/Mozart_MagicFluteOverture",
    "ia:MusopenCollectionAsFlac/Haydn_StringQuartetInDMajorOp.64",
    "ia:MusopenCollectionAsFlac/Beethoven_EgmontOvertureOp.84",
    "ia:MusopenCollectionAsFlac/Mendelssohn_ItalianSymphony",
    "ia:MusopenCollectionAsFlac/Borodin_StringQuartetNo.2inDMajor",
    "ia:MusopenCollectionAsFlac/Brahms_SymphonyNo.1inCMinor",
    "ia:MusopenCollectionAsFlac/Mozart_MarriageOfFigaro",
    "ia:MusopenCollectionAsFlac/Beethoven_CoriolanOverture",
    "ia:MusopenCollectionAsFlac/Schubert_SonataInAMinorD.959",
    "ia:MusopenCollectionAsFlac/Suk_Meditation",
    "ia:MusopenCollectionAsFlac/Mendelssohn_ScottishSymphony",
    "oa:2342",
];

const ARTISTS: &[&str] = &[
    "ia:jamendo-158415", "ia:jamendo-109465", "oa:2598", "ia:jamendo-110422", "oa:18414", "ia:jamendo-151942", "oa:5449", "ia:jamendo-148894",
    "ia:jamendo-120936", "ia:jamendo-602837", "ia:jamendo-187869", "ia:jamendo-122870", "ia:jamendo-116452", "ia:jamendo-462675",
    "ia:jamendo-110757", "oa:1389", "ia:jamendo-118840", "ia:jamendo-117502", "oa:2326", "ia:jamendo-159858", "oa:7824",
];
