//! How a fault rule comes back after the node has stopped.
//!
//! A stored state is good for some rules and wrong for others, and no field of the card says for which. So each rule of
//! the library has a row in [`TABLE`] with its class, and a rule without one is refused. A row holds for one program:
//! its key is that of the source, so a library that changes a program needs a new row.
//!
//! No rule goes on from a stored state yet. Today the class decides only whether a rule is loaded.
//!
//! # How a class is found
//!
//! A person reads the rule's card and its program before its row is written or changed, and never goes by the name of
//! the rule or by its last class. What the program remembers decides:
//!
//! - How long something has lasted, what the last readings were and a sum over them are [`DelayAndWindow`]. So are
//!   crossings that are counted in a rolling window, as in HW-0011, VAV-0005 and VFD-0004: their count is an average
//!   over the last readings, and a stop in which the rule missed no reading takes none of them away.
//! - A total of all events since the start, which the program looks at only at instants of its own, is [`Counter`].
//! - A judgement of a whole local day, whose date the host gives as an input, is [`Daily`].
//!
//! **What a card says about a restart is about a fresh start** (design lead, 2026-12-24, AIO-685). AHU-0027, the
//! forgotten override, says that its duration does not survive a restart, and other cards ask for a full window after
//! one. That is what `delayOnInit` does in an engine that begins anew. A rule that goes on from its state has missed no
//! reading, so its time was watched without a gap. Such words therefore take no rule out of [`DelayAndWindow`]: only a
//! program does that keeps a count of events as above, reads a date or judges a whole day.
//!
//! A rule that is none of the three has no row until the design says how it comes back.
//!
//! A card can change while its program does not. Then the key stays and no test says so, so whoever moves the library
//! reads the changes of the cards as well.

use super::{ProgramKey, RuleError};

/// What a restart of the node leaves of a rule's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RestartClass {
    /// Its state is how long something has lasted, a window of its last readings or a sum over them. That stays true over
    /// a stop in which the rule missed no reading, so it may go on from the state of its last frame. After a longer stop
    /// it starts fresh.
    DelayAndWindow,
    /// It judges a whole local day, at the end of it. After a fresh start, the day that has begun is not judged. It is
    /// fresh after every stop for now: what it needs beside its state to go on comes with AIO-464.
    Daily,
    /// It counts events, and looks at their total at instants of its own. It starts fresh after every stop, however short.
    Counter,
}

/// A rule's id, the key of its program as [`ProgramKey`] prints it, and its class.
pub(super) type Row = (&'static str, &'static str, RestartClass);

impl RestartClass {
    /// Whether a rule of this class ever goes on from a stored state. Of one that does not, nobody looks for a snapshot.
    ///
    /// A [daily](Self::Daily) rule does not. Without the node's own records of the day, one that went on could close a day
    /// wrongly. AIO-464 brings them and decides when it may.
    #[must_use]
    pub const fn may_go_on(self) -> bool {
        match self {
            Self::DelayAndWindow => true,
            Self::Daily | Self::Counter => false,
        }
    }

    /// The class that `rows` gives to the rule with this id and this program.
    ///
    /// # Errors
    ///
    /// [`RuleError::NoRestartClass`] when there is no such row. One for another program of the same rule does not count.
    pub(super) fn of(rows: &[Row], id: &str, key: ProgramKey) -> Result<Self, RuleError> {
        let program = key.to_string();
        let mut rows = rows.iter();
        let row = rows.find(|(rule, of, _)| *rule == id && *of == program);
        row.map(|&(_, _, class)| class)
            .ok_or_else(|| RuleError::NoRestartClass {
                id: id.to_owned(),
                key,
            })
    }
}

use RestartClass::{Counter, Daily, DelayAndWindow};

/// One row for each rule of the library at the commit in the root `Cargo.toml`, and no other. The tests hold it against
/// the library.
#[rustfmt::skip] // One line for each rule, so that a changed one is one line of a diff.
pub(super) const TABLE: &[Row] = &[
    ("AHU-0001", "cbcf2274557e4b7fb9dfc6083dad9ec1331871204c794d41193762894c33057d", DelayAndWindow),
    ("AHU-0002", "a36819f3c405fae7bd09fd1a7cbc9be637474bd6633eee538f5fd243c6875467", DelayAndWindow),
    ("AHU-0003", "55d9fe076f8197a2fc71479e630378aa790384f89343453dbb41050fb864839d", DelayAndWindow),
    ("AHU-0004", "c183bd46ac36652a00d53027286b4d6a88371f0e2b69fdf111d913c0840953b6", Counter),
    ("AHU-0005", "84fa5dbbce617662a3493cafe2eb5a7fde3590a6c5ff8af4ce54c1723545e184", DelayAndWindow),
    ("AHU-0006", "cbcd3e64569b4e64349dbf27b3379ec60a48c60c0b19cd275dec31cf8927bfcd", DelayAndWindow),
    ("AHU-0007", "4c9f015658cc457339138601f3bde00a135e213771d7c6d783b8ae2b646e0e5d", DelayAndWindow),
    ("AHU-0008", "97d624849912b31f6478b204f4fcb26043ac497dfa1a7e4e488efbf76353c15d", DelayAndWindow),
    ("AHU-0009", "912339455ab34d595501634584241018a18ee6e3c7170e10ff49bb8dace0d338", DelayAndWindow),
    ("AHU-0010", "d527afecde92d6330e1d50f2d6e370a5095440f212d9aab3175daaf82dac8a83", DelayAndWindow),
    ("AHU-0011", "c90d653a0ee9a9042af1f962bfc19b54b4dc00db235292267033a4b7b7decd64", DelayAndWindow),
    ("AHU-0012", "0205f13afde8032e08f62602d413ff7c0357f23b8c1763ad443bceaf5560c0f8", DelayAndWindow),
    ("AHU-0013", "402df446ca66aff8143090ea35307d8e408e1d3ba667e59b9dfe2c61b277c33e", DelayAndWindow),
    ("AHU-0014", "20b4d23184386ffe642959bbf5ba6e2b378fd247fb5e7800c749ac22e37fc762", DelayAndWindow),
    ("AHU-0015", "30d8ab2c347c844013ba1f47a01e2864aa3de3579a53750c7606406fc6e355eb", DelayAndWindow),
    ("AHU-0016", "8a61057a4e759ab9317234735b028a6a795f963a206a284869ac11a3d98cfc16", DelayAndWindow),
    ("AHU-0017", "7d51216d239815c9ce4311723d29ce09766f8cebe9d812f4cf9e3e1fa5022ea0", DelayAndWindow),
    ("AHU-0018", "27b0ce47ebeb56e450c4d4db21d20d5db4396c4e5a317d758377863da8f5d03c", DelayAndWindow),
    ("AHU-0019", "35ce3728fd42f145c4b77dbc4a58c19363612ffd631c6b9ef0c973776e8abb90", DelayAndWindow),
    ("AHU-0020", "a17d248097fd19090a40c1a13774527556954a8ca3342b9a7ad777b8f26f930b", DelayAndWindow),
    ("AHU-0021", "5c36a1e2daab2c6b76da796372cc0acc1d7d801d82c36f1783af1eb7638b826d", DelayAndWindow),
    ("AHU-0022", "0b9b27cbc694acc8f1c675f5870fd332a58b603512900bf3ea322f4b2e9479dc", DelayAndWindow),
    ("AHU-0023", "7d7066851efe66ac8243d9d338c71c3e63c8dd0bb70d27be3a77a6dc1501094a", Daily),
    ("AHU-0024", "dea707cdc574fda02e610a30e352edff01b0a1825a7331dc07e777bb27775b31", Daily),
    ("AHU-0025", "4c23a545906cfeb82616982f83f0797e7b5e6a2006942ef3f206c7236164ad43", DelayAndWindow),
    ("AHU-0026", "c59bc7552e5b281cbf28e9a3a5507c198d6a3808744e441cfccc9a649077449d", DelayAndWindow),
    ("AHU-0027", "6880cbf91cd21917d59c344e2aedeb862fa193add26ce9ac40bd2619b66988a5", DelayAndWindow),
    ("AHU-0028", "b7702308084769a8ffec22142fd1b53bdee93d8fd3f79fd413165df1a0d068d9", DelayAndWindow),
    ("AHU-0029", "aa5024cafe6bba90a3ab0c299e564a1f75d95ca6566ccb8321d533f273e165f8", DelayAndWindow),
    ("AHU-0030", "72738b4e3fbf2ed5e978d72ba1b37154d3e76076607c10fb96d3429915f12ae2", DelayAndWindow),
    ("AHU-0031", "ac633d6b81d3d5143ee50c4829ffa062b5656d745980a02e098b7ab3fdf93f5c", DelayAndWindow),
    ("AHU-0032", "382f3de24bf2ca7df6f5a3de31a3844bf792c570b03b07b744fe6a6acd758653", DelayAndWindow),
    ("AHU-0033", "18a237e4349fe6d0fa1a2510b1f9d7a35b6e6b2a9dedf0c26aaf03320c24dcd7", DelayAndWindow),
    ("AHU-0034", "afdfd6af27723c8be104824d0551a4a642a890bdae2325a1598c97404509d1ac", DelayAndWindow),
    ("AHU-0035", "f08d5ca224fbdf2c84adf2111ce4b06fb6779275bcd42c04c4f7341b68282a80", DelayAndWindow),
    ("AHU-0036", "9f7edd5b592e6f98b91a24de069f4fbaa85150706244f387371581c0083ebc89", DelayAndWindow),
    ("AHU-0037", "997e04442b9c8c53412093ca7a732b5c125d934bf402ca7a0dc0de0aabff8c47", DelayAndWindow),
    ("AHU-0038", "9c053138a69d93770540f8154dcae7de09fb3e5fcb447dfd94792d3f0c3a2014", DelayAndWindow),
    ("AHU-0039", "482bacd889ba002194823cd71cc087b134d5fce31424534759a9ea2aebd798a2", DelayAndWindow),
    ("CHW-0001", "50ebea7042c157ae64cba8bb9e82fb45874117a75e88369e5017e2ea984bca23", DelayAndWindow),
    ("CHW-0002", "e33450c31bd051ee65b9a9be0609d6980459b08cd85ce4ee014a7911032f7855", DelayAndWindow),
    ("CHW-0003", "a91eac32003136de21b1edbcb87c618e9740d0c25f77b207228d8b566b2e89bb", DelayAndWindow),
    ("CHW-0004", "18bbfd3b321848953ade4501db4a76591f34982923bf6015a39101630639693f", DelayAndWindow),
    ("CHW-0005", "e10241e99e57ef2206a960483780f9a5093594523541522db02fedfbf11da76c", DelayAndWindow),
    ("CHW-0006", "c49242459a8486cd6a8172af530fdcc6e9a3e2f6330dd74a2c4839c75da5c03a", DelayAndWindow),
    ("CHW-0007", "7d74b052ca51c70c6b2d820b9afbcc34cab50861268b152954dc55462d62c44c", DelayAndWindow),
    ("CHW-0008", "6c00d7c59d34bb8f6c433a8cc5365b355cd418a746bce0b72d24e9fed76382dd", DelayAndWindow),
    ("CHW-0009", "393babda5ea8494861cb715fad92fab4d7eddb3c0afc149b937c110907f40fb8", Counter),
    ("ERV-0001", "2421849778932b12013d318053346640dc978e8bdf22672bfcb0cf57190a2e5f", DelayAndWindow),
    ("ERV-0002", "1d3950aaa56a5f63c92154753fb1e9affc59fcafada19991568a61c1779acb4c", DelayAndWindow),
    ("ERV-0003", "251415396734e5aabe6c8785b979db4e20b2d852e49b2b782c2f806f0da87c50", DelayAndWindow),
    ("ERV-0004", "7236310659e94f54ac5358e6736952e75809dd29adaf27f2e4a1dc2bd0bf6f7d", DelayAndWindow),
    ("ERV-0005", "d3151507312fbe90ae3fa96bc8f51e1f4c331b5df8cb10c161729ca0c251c5cc", DelayAndWindow),
    ("FCU-0001", "32e835930aef50429cabc7ee2b22f49a45f2ab074adafa4e4aa72a16ed79a18e", Counter),
    ("FCU-0002", "32d3ce136ef6cf644903de44bc4a3f4449a056fd7159d7b7a871bcb49479b257", DelayAndWindow),
    ("FCU-0003", "2c3db24f809c69a07a1c5964a5088987dcde9696788e05fa5a85c375e7717987", DelayAndWindow),
    ("FCU-0004", "c30dd4ad88b606797ff041c0a8377f17cfc42e457a63b8cd76a69f3e73b38d1b", DelayAndWindow),
    ("FCU-0005", "f9cd9f966c513b626e3916a8d4bad897269ccb688c59489d0c6f2d6d3c32a251", DelayAndWindow),
    ("FCU-0006", "717f3b4db2c0d5c31be244b85cfca0250e45a36d3f6f402b0fed8ef90dbf47f9", DelayAndWindow),
    ("FCU-0007", "046761368bb4d06ed7b7a12dc53e335115878dfa659396f89327911ef0c3d3b5", DelayAndWindow),
    ("FPB-0001", "bea7c30620c0ee1c40a31ee25982d5dc27c0c49f859e37c2cb4bb19fb2fd88b2", DelayAndWindow),
    ("FPB-0002", "97153493db57ae58981b98c908a258133796f07db0b9a71c6c2362f4089a7d55", DelayAndWindow),
    ("FPB-0003", "33d3a34ce599adb4c1bdbd476288214d886959648a363bab5ee238cf4d6b6e0c", DelayAndWindow),
    ("FPB-0004", "d82a1922088cac5276af36d838331066bc39f72ac33f9ef89462283f41187fd3", DelayAndWindow),
    ("FPB-0005", "97062644489dedc6d7c193d075ca9971020355f3528a948d748ee69fd946cf0a", DelayAndWindow),
    ("FPB-0006", "81d390740354843c5c376b8844642b7614e1005bcc3557a65e575343445b0942", DelayAndWindow),
    ("HP-0001", "7cbfe4690292cd7c692408db75b06e1e260e1b0ff1c10874601b3c01eeba86cc", DelayAndWindow),
    ("HP-0002", "8ef3b36b75dfb58e3e0ad018ee102911bcaf5ec0d02424c2a1c56298d6f42dbc", Counter),
    ("HP-0003", "a9acf97d8723f73761cb040ac95fd8ef3d8fc9cd1edf4c195c28f826e43c443b", DelayAndWindow),
    ("HP-0004", "3f7c95526706f56d27793a67429e650ce776024689f578397ac1f2ca5c0809a3", DelayAndWindow),
    ("HP-0005", "51d8e0d995acbe12a494303745b7954bfea404fcf061f1caf83e81912cadbfd0", DelayAndWindow),
    ("HP-0006", "2c66e429506be85ab9d094067cd7a8f6dd1ca865d8abca35f8de24f6fde7a736", DelayAndWindow),
    ("HP-0007", "1bafd726a4ffa5dcdbfe4d415e89721b4dc84899199133d14fcce21d94ff814b", DelayAndWindow),
    ("HP-0008", "458f1ddb900745b5bf6785162dc161345b37362bef1def5d90de1f788cc8d593", DelayAndWindow),
    ("HW-0001", "c9b572e3baeecf7f3a497b7f2a160ec0f17a02071ff22a4ee20d44df02ea6b94", Counter),
    ("HW-0002", "38bdb6d0327cb92de7f4a23107d4da4ded47110be347bffa745b2dc006930e09", DelayAndWindow),
    ("HW-0003", "9e323d5f9a9024c5df53b9cd5afc2da3d0cc89c5f49f60aacd0430fe9567d3ec", DelayAndWindow),
    ("HW-0004", "49d65f3ab764f6c5d292e37f99164facad538431b97bbf53c7442bb042c83316", DelayAndWindow),
    ("HW-0005", "a74aad0f2b8e134956d2854854061b6d1cc46eff569e3faba8886b45d6b3e2af", DelayAndWindow),
    ("HW-0006", "ee289e9b3089b691bc4d3055ca4c7207a0bcd451a27268f0c22a8bfea54ddcea", DelayAndWindow),
    ("HW-0007", "981609ceb43c457acfb2a33b3d7fe6c3d2ffd8657504a566b326336351d32c33", DelayAndWindow),
    ("HW-0008", "46add182ca7e9e266bbcf4477b146fcb3784566872a872d9bbae60fa49c92529", DelayAndWindow),
    ("HW-0009", "a78ff696ae4e37b6dbc6b75fa5dbbb696dcc97e50ec7dba126e23744956fce60", DelayAndWindow),
    ("HW-0010", "df9b205d1673446d87e38b5ada0c7c14614b1ae7535b4381d0e340fb2828cbc4", DelayAndWindow),
    ("HW-0011", "38f712fda908eebdff2d139f616536a2cd00fbd880892513f92814dc6c467035", DelayAndWindow),
    ("HW-0012", "accd31dbcad491350cadf76ac03ce26e16582f3f9aa713fdb5b19ee577c58773", DelayAndWindow),
    ("HX-0001", "7df3a5b7eb8a59dd932c13cc5970fb56e761776b3a182a920b230054ac18cb3a", DelayAndWindow),
    ("HX-0002", "4656dcbfe06818ae8d714e9d2ebf1f0d313fbf9af2192365e3c74063260f92eb", DelayAndWindow),
    ("HX-0003", "2fe58888cb145bc531e92ac2114e2add32d70c7293a6b7111370b6ea44716de6", DelayAndWindow),
    ("PMP-0001", "e571ba5d5385eaa9b08d4e71ee7e5c30a10f04b41065637d64f0c80cdb60f45c", DelayAndWindow),
    ("PMP-0002", "bf9655908472da817a1fd1df986db2f4d51f4f45426424225bbebadc11731f50", DelayAndWindow),
    ("PMP-0003", "b2a5d63336be0230e8d062676fea74597d8ecc4f3bbb3f27f854f9aea9c43338", DelayAndWindow),
    ("PMP-0004", "363fb192c6fc6f9f299b5b19789919067cc4751271f04ba418b3fc9b59e3be13", Counter),
    ("PMP-0005", "c95378e7e086157f4c81772a3f585b9ca41739a55afd64ba3b2431f891b2ca21", DelayAndWindow),
    ("PMP-0006", "ae1a86a7b9345b14e4dc7605e913f47fe4fc08c96c8395a11d2b6bd31eefaef3", DelayAndWindow),
    ("RTU-0001", "950cf16cecba38538ca24f80061dc2287e4847bffbfb57ed384331c275178a6c", Counter),
    ("RTU-0002", "412e6c7ee007a24ac142f961c9ca3d45fd81020885f18650f7b967b6ff3232a1", DelayAndWindow),
    ("RTU-0003", "eed56d8a8cd6e2000bbcada12923544d301370ce744ce8f4f606b2b4dc2c334b", DelayAndWindow),
    ("RTU-0004", "45a182c906364c7b793fc5add6d101d6f7be88479a84643af2ddd9afbf7de669", DelayAndWindow),
    ("RTU-0005", "8976edf800d84c7259473a4dccc71ebd5946450aafd316d82c3a3bf6dbcd9a88", DelayAndWindow),
    ("RTU-0006", "b272ab400d4bfc2f843d653d2ddc4e08d0610e75cbc157ca9a05cd1fffcba1b2", DelayAndWindow),
    ("RTU-0007", "a718b062ea57ae0d01f1555e407be888e6f8c9c4094f1459ac883231a395e318", DelayAndWindow),
    ("RTU-0008", "32dbc0aa92a5c8f66d79e6092339f3ac565575a69ed6a854e03a986a70eb7f22", DelayAndWindow),
    ("RTU-0009", "58b6004487bb79a2bb37af07b643bc29919ce289a50eed323792a3f6a6990ca4", DelayAndWindow),
    ("RTU-0010", "e48f856fc5e9a9c9785781ccbdaddf8e2acc00d732594458192c70d271e281df", DelayAndWindow),
    ("RTU-0011", "0381f360eda3718f0e97c1c6b41845020cb1bbf2dd7b0cb95c7721d733622dd1", DelayAndWindow),
    ("SYS-0001", "da8f44b74006cad4d05dd06391d2e209a9e48cb435fe1193a5d1c73dee7bcf1f", DelayAndWindow),
    ("SYS-0002", "87395b7a41133623c973b16578e0339c768a5e46bd307fbac62a26efa2baa50a", DelayAndWindow),
    ("SYS-0003", "20b2e4f4a725c08de358f5f4d0d28f44f98e9939e8bdc7c8c6d2a02a2ecb83b5", DelayAndWindow),
    ("SYS-0004", "3c810e43237f249c120841ca916190e25177916df1b2abd263a3c2e37d715a16", DelayAndWindow),
    ("SYS-0005", "566209674c2cc5373a64db287d71bb932ba5ef32e6629023b8d2033f08fa687e", DelayAndWindow),
    ("SYS-0006", "8c23be92d8bf54135f90f6063a55603f52c0685662253c44dd2910339ea8291a", DelayAndWindow),
    ("SYS-0007", "202d8f6aa985f989398eca73c2336217d020ba787205639dff1dba628c766823", DelayAndWindow),
    ("SYS-0008", "d3fdefda57baac633c5a7c97f24c20976c30f505f465e12be5df2f34a758c995", DelayAndWindow),
    ("SYS-0009", "ebdec164d78f3930c6c51a74de647e9db70717c7edab9cb02317a747fd9f0e4f", DelayAndWindow),
    ("SYS-0010", "858d179e3e08218dcf89e417619074905b42d8618f7bde5517b17897798c1464", DelayAndWindow),
    ("TOWER-0001", "103a0b3ad12a39bf38fbdba09d51a86d7e65903f04d913401a1d29d93345b200", DelayAndWindow),
    ("TOWER-0002", "1019af625a2569b3a54b0cb700fb7d65a548de08cbf15f7133e3718a1e692cae", DelayAndWindow),
    ("TOWER-0003", "b785a6c6f7151146c426c7758a78678a46ca5ef9c7514d47bff61db6d81b6c09", Counter),
    ("TOWER-0004", "e9956d6eedf37d071cb040cfeb88c3d3bba007ac49e44c366f1996c0e0ccfef5", DelayAndWindow),
    ("TOWER-0005", "b8c2c92b069dd2bb0ff6cd67d35db2a7af924f3da6b7050b5ef6fd6d67be79f6", DelayAndWindow),
    ("TOWER-0006", "9ef7b0783b973e39b7a0171c5352db55834085faf77fd930480f586f3a2f0168", DelayAndWindow),
    ("VAV-0001", "30f57de2873529316008646e8ecfa2e7d61460e1a4f9d0364d560aa08aeb0840", DelayAndWindow),
    ("VAV-0002", "de65f6b4e79243ac0cdfc7a4aa3fb1010ee43cd2affedfbdf39b36c750a56ba7", DelayAndWindow),
    ("VAV-0003", "63b180e9224c4c58a78a279e9952e8f2163974f0d8481e4c9e945cf7aa93bf25", DelayAndWindow),
    ("VAV-0004", "d9cec7fe0650d6705618f8e4af59b18e180dfbbace3b67a00ee3be34962d90f4", DelayAndWindow),
    ("VAV-0005", "11d298e4a8d35749768ee490e743395e05b357f97fd150178213bc1d6d59e7a3", DelayAndWindow),
    ("VAV-0006", "b3c8d7c8252792c1ee9a613417ed18d50a8080f80796e15f6f4a9d618bc51c43", DelayAndWindow),
    ("VAV-0007", "657a9fe10b1985720153010cc8e84aebdb923c5bc512ce0b7e731289c5f679e0", DelayAndWindow),
    ("VAV-0008", "e10d03601f43a08b214222c60d3a89c2712570d3d4f6345aa72305366208a97e", DelayAndWindow),
    ("VAV-0009", "6a36374eb6ebec2154f4bac46c9045d316f4dc0de73f4d38402c8b98404a79ef", DelayAndWindow),
    ("VAV-0010", "73c4de52b65e29820e37ef45e406570d10ed1492836fbd2ed561e4bc419f3dcd", DelayAndWindow),
    ("VFD-0001", "620ce16474d4c76236d7e70fe283e91da4426e42f9d4b058015efd55726249ea", DelayAndWindow),
    ("VFD-0002", "999e43ae6687f05b0efce0cce79087a4e7d47080084a26049085c8d4397b171c", DelayAndWindow),
    ("VFD-0003", "1ab7bf0f844d87be4540952e156e67d1cdf9fc732efbd98cde527b7eb0e76b53", DelayAndWindow),
    ("VFD-0004", "42d0b71590cf3ad9f0d5b0f3d4ed569df31420b0345606801012d0e7f6578e29", DelayAndWindow),
    ("VFD-0005", "2fc10dc608ae185640b582c233c76bc83e6ab54b334d3c338bd4fcb8640599ff", DelayAndWindow),
];

#[cfg(test)]
mod tests;
