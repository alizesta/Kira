//! Curated feed sources per character (ported from the previous implementation's list).
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub character: &'static str,
    pub category: &'static str,
    pub label: &'static str,
    /// Empty for Google News searches (see `google`).
    pub url: &'static str,
    /// Keep only health/medicine entries (general Iranian publishers).
    pub health_filter: bool,
    /// (query, language) of a Google News RSS search over the last 7 days.
    pub google: Option<(&'static str, &'static str)>,
}

impl Source {
    pub fn feed_url(&self) -> String {
        match self.google {
            None => self.url.to_owned(),
            Some((query, lang)) => {
                let (hl, gl, ceid) = if lang == "fa" {
                    ("fa", "IR", "IR:fa")
                } else {
                    ("en-US", "US", "US:en")
                };
                format!(
                    "https://news.google.com/rss/search?q={}&hl={hl}&gl={gl}&ceid={}",
                    encode(&format!("{query} when:7d")),
                    encode(ceid)
                )
            }
        }
    }

    pub fn is_google(&self) -> bool {
        self.google.is_some()
    }

    pub fn display_label(&self) -> String {
        if self.is_google() {
            format!("Google News · {}", self.label)
        } else {
            self.label.to_owned()
        }
    }
}

/// application/x-www-form-urlencoded style (space as `+`).
fn encode(v: &str) -> String {
    let mut out = String::new();
    for b in v.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn for_character(character: &str) -> Vec<&'static Source> {
    SOURCES
        .iter()
        .filter(|s| s.character == character)
        .collect()
}

const HEALTH_WORDS: [&str; 33] = [
    "سلامت",
    "بهداشت",
    "پزشک",
    "پزشکی",
    "درمان",
    "بیمار",
    "بیماری",
    "دارو",
    "دارویی",
    "تغذیه",
    "غذا",
    "ویتامین",
    "مکمل",
    "واکسن",
    "واکسیناسیون",
    "آنفلوآنزا",
    "کرونا",
    "سرطان",
    "قلب",
    "دیابت",
    "فشار خون",
    "روانشناسی",
    "سلامت روان",
    "وزارت بهداشت",
    "دانشگاه علوم پزشکی",
    "سازمان غذا و دارو",
    "health",
    "medical",
    "medicine",
    "nutrition",
    "vitamin",
    "vaccine",
    "disease",
];

pub fn is_health_text(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("hospital") || HEALTH_WORDS.iter().any(|w| t.contains(w))
}

pub const SOURCES: &[Source] = &[
    Source {
        character: "kira",
        category: "gaming_news",
        label: "IGN",
        url: "https://www.ign.com/rss/v2/articles/feed",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_news",
        label: "PC Gamer",
        url: "https://www.pcgamer.com/rss/",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_news",
        label: "GameSpot",
        url: "https://www.gamespot.com/feeds/news/",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_news",
        label: "Eurogamer",
        url: "https://www.eurogamer.net/feed",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_news",
        label: "Kotaku",
        url: "https://kotaku.com/feed",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_news",
        label: "Polygon",
        url: "https://www.polygon.com/rss/index.xml",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_news",
        label: "Rock Paper Shotgun",
        url: "https://www.rockpapershotgun.com/feed",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_rumor",
        label: "Reddit GamingLeaksAndRumours",
        url: "https://www.reddit.com/r/GamingLeaksAndRumours/.rss",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_community",
        label: "Reddit Games",
        url: "https://www.reddit.com/r/Games/.rss",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_community",
        label: "Reddit PCGaming",
        url: "https://www.reddit.com/r/pcgaming/.rss",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_social",
        label: "X @Wario64",
        url: "https://fxtwitter.com/Wario64/feed.xml?count=6",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_rumor",
        label: "X @billbil_kun",
        url: "https://fxtwitter.com/billbil_kun/feed.xml?count=6",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_report",
        label: "X @PlaystationSize",
        url: "https://fxtwitter.com/PlaystationSize/feed.xml?count=6",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_report",
        label: "X @tomwarren",
        url: "https://fxtwitter.com/tomwarren/feed.xml?count=6",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_report",
        label: "X @jasonschreier",
        url: "https://fxtwitter.com/jasonschreier/feed.xml?count=6",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_rumor",
        label: "X @Shpeshal_Nick",
        url: "https://fxtwitter.com/Shpeshal_Nick/feed.xml?count=6",
        health_filter: false,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_rumor",
        label: "X @AestheticGamer1",
        url: "https://fxtwitter.com/AestheticGamer1/feed.xml?count=6",
        health_filter: false,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "سلامت نیوز",
        url: "https://www.salamatnews.com/rss.xml",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "بهداشت نیوز",
        url: "https://behdasht.news/rss-fa.xml",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "ایسنا",
        url: "https://www.isna.ir/rss",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "مهر",
        url: "https://www.mehrnews.com/rss",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "تسنیم",
        url: "https://www.tasnimnews.com/fa/rss/feed/0/0/8/1/TopStories",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "باشگاه خبرنگاران جوان",
        url: "https://www.yjc.ir/fa/rss/allnews",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "خبرآنلاین",
        url: "https://www.khabaronline.ir/rss",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "ایرنا",
        url: "https://www.irna.ir/rss",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "تابناک",
        url: "https://www.tabnak.ir/fa/rss/allnews",
        health_filter: true,
        google: None,
    },
    Source {
        character: "mika",
        category: "iran_health",
        label: "عصر ایران",
        url: "https://www.asriran.com/fa/rss/allnews",
        health_filter: true,
        google: None,
    },
    Source {
        character: "kira",
        category: "gaming_news",
        label: "game industry",
        url: "",
        health_filter: false,
        google: Some(("video game industry news studios publishers", "en")),
    },
    Source {
        character: "kira",
        category: "game_releases",
        label: "releases and deals",
        url: "",
        health_filter: false,
        google: Some((
            "new video game releases OR free games OR game update OR game sale",
            "en",
        )),
    },
    Source {
        character: "kira",
        category: "gaming_hardware",
        label: "gaming hardware",
        url: "",
        health_filter: false,
        google: Some((
            "gaming PC OR graphics card OR GPU OR PlayStation OR Xbox OR Nintendo Switch",
            "en",
        )),
    },
    Source {
        character: "kira",
        category: "gaming_rumor",
        label: "leaks",
        url: "",
        health_filter: false,
        google: Some(("video game leak OR rumor OR reportedly", "en")),
    },
    Source {
        character: "kira",
        category: "gaming_news",
        label: "اخبار بازی",
        url: "",
        health_filter: false,
        google: Some(("اخبار بازی ویدیویی", "fa")),
    },
    Source {
        character: "ren",
        category: "economy_markets",
        label: "economy",
        url: "",
        health_filter: false,
        google: Some((
            "economy OR inflation OR central bank OR interest rates OR stock market",
            "en",
        )),
    },
    Source {
        character: "ren",
        category: "economy_markets",
        label: "forex and commodities",
        url: "",
        health_filter: false,
        google: Some(("forex OR exchange rate OR gold price OR oil price", "en")),
    },
    Source {
        character: "ren",
        category: "crypto",
        label: "crypto",
        url: "",
        health_filter: false,
        google: Some(("Bitcoin OR Ethereum OR cryptocurrency OR crypto ETF", "en")),
    },
    Source {
        character: "ren",
        category: "digital_technology",
        label: "technology",
        url: "",
        health_filter: false,
        google: Some((
            "AI OR semiconductor OR cybersecurity OR fintech OR telecom -gaming -\"video games\"",
            "en",
        )),
    },
    Source {
        character: "ren",
        category: "economy_markets",
        label: "اقتصاد و بازار",
        url: "",
        health_filter: false,
        google: Some(("اقتصاد بازار بورس دلار طلا", "fa")),
    },
    Source {
        character: "ren",
        category: "crypto",
        label: "ارز دیجیتال",
        url: "",
        health_filter: false,
        google: Some(("ارز دیجیتال بیت کوین", "fa")),
    },
    Source {
        character: "mika",
        category: "weather",
        label: "weather",
        url: "",
        health_filter: false,
        google: Some((
            "weather forecast OR cold wave OR heat wave OR storm warning",
            "en",
        )),
    },
    Source {
        character: "mika",
        category: "nutrition",
        label: "nutrition",
        url: "",
        health_filter: false,
        google: Some((
            "nutrition OR healthy eating OR vitamins OR diet research",
            "en",
        )),
    },
    Source {
        character: "mika",
        category: "medical_science",
        label: "medical science",
        url: "",
        health_filter: false,
        google: Some((
            "medical research OR clinical trial OR vaccine OR public health OR WHO",
            "en",
        )),
    },
    Source {
        character: "mika",
        category: "seasonal_wellness",
        label: "wellness",
        url: "",
        health_filter: false,
        google: Some((
            "sleep OR hydration OR immune health OR flu season prevention",
            "en",
        )),
    },
    Source {
        character: "mika",
        category: "medical_science",
        label: "سلامت و پزشکی",
        url: "",
        health_filter: false,
        google: Some(("سلامت پزشکی تغذیه بیماری", "fa")),
    },
    Source {
        character: "mika",
        category: "weather",
        label: "هواشناسی",
        url: "",
        health_filter: false,
        google: Some(("هواشناسی پیش بینی هوا", "fa")),
    },
];
