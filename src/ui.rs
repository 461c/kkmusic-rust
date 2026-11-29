use crate::{
    api::Api,
    model::{time, Activity, Collection, LyricText, Person, Song},
    player::{self, Output},
};
use eframe::egui::*;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
enum Page {
    Explore(String),
    NewAlbums,
    Mine,
    LikedSongs,
    Cloud,
    People,
    Profile(u64, Section),
    Albums,
    Playlist(Collection),
    FollowedArtists,
    Search(String),
    SearchCards(String, u32),
    Album(Collection),
    ArtistAlbums(Collection),
    ArtistVideos(Collection),
    Video(u64, String),
    Artist(Collection),
    Daily,
    Fm,
    Queue,
    Settings,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Section {
    Activity,
    Week,
    All,
    Follows,
    Fans,
    Created,
    Saved,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Content {
    person: Option<Person>,
    favorites: Option<Vec<u64>>,
    people: Vec<Person>,
    events: Vec<Activity>,
    cursor: i64,
    covers: Vec<Collection>,
    collection: Option<Collection>,
    songs: Vec<Song>,
    ids: Vec<u64>,
    offset: usize,
    more: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    base: String,
    quality: String,
    device: String,
    theme: String,
    theme_color: String,
    lyric_size: f32,
    lyric_mode: u8,
    lyrics_background: bool,
    floating: bool,
    show_play_counts: bool,
    cover_play_button: bool,
    song_subtitle: bool,
    close_action: String,
    volume: f32,
    cache: bool,
    cache_mb: u64,
    offline: bool,
    repeat: u8,
    shuffle: bool,
    categories: Vec<String>,
    lastfm_name: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            base: String::new(),
            quality: "exhigh".into(),
            device: String::new(),
            theme: "自动".into(),
            theme_color: "default".into(),
            lyric_size: 28.,
            lyric_mode: 1,
            lyrics_background: true,
            floating: true,
            show_play_counts: true,
            cover_play_button: true,
            song_subtitle: false,
            close_action: "询问".into(),
            volume: 0.7,
            cache: true,
            cache_mb: 8192,
            offline: false,
            repeat: 0,
            shuffle: false,
            categories: crate::categories::defaults(),
            lastfm_name: String::new(),
        }
    }
}
impl Preferences {
    fn portable(&self) -> serde_json::Value {
        use serde_json::json;
        json!({"appearance":match self.theme.as_str(){"深色"=>"dark","浅色"=>"light",_=>"auto"},
            "enabledPlaylistCategories": self.categories,
            "musicQuality":match self.quality.as_str(){"standard"=>json!(128000),"higher"=>json!(192000),"lossless"=>json!("flac"),"hires"=>json!(999000),_=>json!(320000)},
            "lyricFontSize":self.lyric_size.round() as u32,"showLyricsTranslation":self.lyric_mode!=0,
            "lyricsBackground":self.lyrics_background,"floatingPlayer":self.floating,
            "showPlayCounts":self.show_play_counts,"showCoverPlayButton":self.cover_play_button,
            "subTitleDefault":self.song_subtitle,
            "outputDevice":if self.device.is_empty(){"default"}else{&self.device},"automaticallyCacheSongs":self.cache,
            "archiveMode":self.offline,"cacheLimit":if self.cache_mb==0{json!(false)}else{json!(self.cache_mb)},
            "closeAppOption":match self.close_action.as_str(){"退出"=>"exit","收起到托盘"=>"minimizeToTray",_=>"ask"},
            "themeColor": &self.theme_color})
    }
    fn import_portable(&mut self, v: &serde_json::Value) {
        if let Some(values) = v["enabledPlaylistCategories"].as_array() {
            let mut categories = Vec::new();
            for value in values.iter().filter_map(|v| v.as_str()) {
                if crate::categories::GROUPS.iter().any(|(_, names)| names.contains(&value))
                    && !categories.iter().any(|s| s == value) {
                    categories.push(value.to_owned());
                }
            }
            self.categories = categories;
        }
        if let Some(theme) = v["appearance"].as_str().and_then(|s| match s {
            "dark" => Some("深色"),
            "light" => Some("浅色"),
            "auto" => Some("自动"),
            _ => None,
        }) {
            self.theme = theme.into();
        }
        if let Some(color) = v["themeColor"]
            .as_str()
            .filter(|color| theme_color_name(color).is_some())
        {
            self.theme_color = color.into();
        }
        let q = &v["musicQuality"];
        let quality = match q
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| q.to_string())
            .as_str()
        {
            "128000" => Some("standard"),
            "192000" => Some("higher"),
            "320000" => Some("exhigh"),
            "flac" => Some("lossless"),
            "999000" => Some("hires"),
            _ => None,
        };
        if let Some(q) = quality {
            self.quality = q.into();
        }
        if let Some(v) = v["lyricFontSize"].as_f64() {
            self.lyric_size = (v as f32).clamp(18., 52.);
        }
        if let Some(v) = v["showLyricsTranslation"].as_bool() {
            self.lyric_mode = u8::from(v);
        }
        if let Some(v) = v["lyricsBackground"].as_bool() {
            self.lyrics_background = v;
        }
        if let Some(v) = v["floatingPlayer"].as_bool() {
            self.floating = v;
        }
        if let Some(v) = v["showPlayCounts"].as_bool() {
            self.show_play_counts = v;
        }
        if let Some(v) = v["showCoverPlayButton"].as_bool() {
            self.cover_play_button = v;
        }
        if let Some(v) = v["subTitleDefault"].as_bool() {
            self.song_subtitle = v;
        }
        if let Some(v) = v["outputDevice"].as_str() {
            self.device = if v == "default" {
                String::new()
            } else {
                v.chars().take(256).collect()
            };
        }
        if let Some(v) = v["automaticallyCacheSongs"].as_bool() {
            self.cache = v;
        }
        if let Some(v) = v["archiveMode"].as_bool() {
            self.offline = v;
        }
        if v["cacheLimit"] == false {
            self.cache_mb = 0;
        } else if let Some(mb) = v["cacheLimit"].as_u64() {
            self.cache_mb = mb.min(1024 * 1024);
        }
        if let Some(v) = v["closeAppOption"].as_str().and_then(|s| match s {
            "exit" => Some("退出"),
            "minimizeToTray" => Some("收起到托盘"),
            "ask" => Some("询问"),
            _ => None,
        }) {
            self.close_action = v.into();
        }
    }
}
enum Payload {
    Page(Content),
    Video(String),
    Imported(crate::backup::Snapshot),
    Exported(String),
    Audio(std::sync::Arc<[u8]>),
    Lyrics(LyricText),
    Qr(String, String),
    Login(i64, String),
    LastFm(String, String),
    Scrobbled,
    PlaySongs(u64, usize, Vec<Song>),
    CollectionSubscription(u64, bool, bool),
    ArtistSubscription(u64, bool),
    TrackRemoved(u64, u64),
    PlaylistDeleted(u64),
    PlaylistUpdated(u64, String, String, Vec<String>),
    Changed(Option<(u64, bool)>),
}
#[derive(Clone, Copy, PartialEq)]
enum Job {
    Page,
    Audio,
    Lyrics,
    Login,
    Change,
    Scrobble,
    LastFm,
}
struct Event(Job, u64, Result<Payload, String>);
pub struct App {
    #[cfg(windows)]
    desktop: Option<crate::desktop::Desktop>,
    #[cfg(windows)]
    parent: Option<isize>,
    #[cfg(windows)]
    video: Option<crate::video::Video>,
    prefs: Preferences,
    artwork: std::sync::Arc<crate::artwork::Artwork>,
    marks: HashMap<(u64, String), crate::manual_cache::Mark>,
    manual: Option<(u64, crate::manual_cache::Job)>,
    manual_status: String,
    api: Api,
    session: String,
    scope: u64,
    endpoint: String,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    history: Vec<Page>,
    at: usize,
    content: Content,
    cache: HashMap<String, Content>,
    fresh: HashMap<String, Instant>,
    page_id: u64,
    audio_id: u64,
    login_id: u64,
    loading: bool,
    pending_audio: bool,
    status: String,
    search: String,
    queue: Vec<Song>,
    index: usize,
    source_id: u64,
    scrobbled: bool,
    output: Option<Output>,
    duration: f32,
    lyrics: Vec<(f32, String)>,
    lyric_cache: HashMap<(u64, u64), LyricText>,
    show_lyrics: bool,
    tab: usize,
    qr: Option<(String, qrcode::QrCode)>,
    poll: Option<Instant>,
    startup: bool,
    #[cfg(windows)]
    close_dialog: bool,
    #[cfg(windows)]
    quitting: bool,
    #[cfg(windows)]
    hidden: bool,
    focus_search: bool,
    edit_categories: bool,
    saved_people: HashMap<u64, Vec<Person>>,
    identity_id: String,
    alias: String,
    login_identity: String,
    login_password: String,
    login_phone: bool,
    login_country_code: String,
    lastfm_key: String,
    lastfm_token: String,
    mine_tab: usize,
    editing_playlist: String,
    edit_playlist_id: Option<u64>,
    edit_playlist_name: String,
    edit_playlist_description: String,
    edit_playlist_tags: String,
    delete_playlist_confirm: Option<Collection>,
    library_query: String,
    playlist_query: String,
    change_busy: bool,
    favorite_ids: Option<std::collections::HashSet<u64>>,
}
impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        egui_extras::install_image_loaders(ctx);
        let artwork = crate::artwork::Artwork::new();
        ctx.add_bytes_loader(artwork.clone());
        let mut fonts = FontDefinitions::default();
        let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        for path in [
            format!("{win}/Fonts/msyh.ttc"),
            format!("{win}/Fonts/simhei.ttf"),
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".into(),
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert("CJK".into(), FontData::from_owned(bytes).into());
                fonts
                    .families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .push("CJK".into());
                break;
            }
        }
        fonts.font_data.insert(
            "Barlow".into(),
            FontData::from_owned(include_bytes!("../assets/Barlow-Regular.ttf").to_vec()).into(),
        );
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "Barlow".into());
        ctx.set_fonts(fonts);
        let mut prefs: Preferences = cc
            .storage
            .and_then(|s| eframe::get_value(s, "preferences"))
            .unwrap_or_default();
        #[cfg(windows)]
        let session = crate::desktop::session(&prefs.base);
        #[cfg(not(windows))]
        let session = String::new();
        #[cfg(windows)]
        let lastfm_key = crate::desktop::session("last.fm");
        #[cfg(not(windows))]
        let lastfm_key = String::new();
        let api = Api::new(&prefs.base, session.clone()).unwrap_or_else(|_| {
            prefs.base.clear();
            Api::new("", String::new()).unwrap()
        });
        let (tx, rx) = mpsc::channel();
        let scope = player::scope(&prefs.base, &session);
        let queue: Vec<Song> = cc
            .storage
            .and_then(|s| eframe::get_value(s, &format!("queue-{scope}")))
            .unwrap_or_default();
        let index: usize = cc
            .storage
            .and_then(|s| eframe::get_value(s, &format!("index-{scope}")))
            .unwrap_or_default();
        let index = index.min(queue.len().saturating_sub(1));
        let lyric_cache: HashMap<(u64, u64), LyricText> = cc
            .storage
            .and_then(|s| eframe::get_value(s, "multilingual-lyrics"))
            .unwrap_or_else(|| {
                let old: HashMap<(u64, u64), String> = cc
                    .storage
                    .and_then(|s| eframe::get_value(s, "lyrics"))
                    .unwrap_or_default();
                old.into_iter()
                    .map(|(k, original)| {
                        (
                            k,
                            LyricText {
                                original,
                                ..Default::default()
                            },
                        )
                    })
                    .collect()
            });
        let restored = queue.get(index);
        let lyrics = restored
            .and_then(|s| lyric_cache.get(&(scope, s.id)))
            .map_or_else(Vec::new, |s| s.lines(prefs.lyric_mode));
        let duration = restored.map_or(0., |s| s.seconds);
        Self {
            #[cfg(windows)]
            desktop: crate::desktop::Desktop::new(ctx).ok(),
            #[cfg(windows)]
            parent: crate::video::parent(cc),
            #[cfg(windows)]
            video: None,
            artwork,
            marks: cc
                .storage
                .and_then(|s| eframe::get_value(s, "manual-marks"))
                .unwrap_or_default(),
            manual: None,
            manual_status: String::new(),
            endpoint: prefs.base.clone(),
            prefs,
            api,
            scope,
            session,
            tx,
            rx,
            history: vec![Page::Explore("全部".into())],
            at: 0,
            content: Content::default(),
            cache: cc
                .storage
                .and_then(|s| eframe::get_value(s, "snapshots"))
                .unwrap_or_default(),
            fresh: HashMap::new(),
            page_id: 0,
            audio_id: 0,
            login_id: 0,
            loading: false,
            pending_audio: false,
            status: String::new(),
            search: String::new(),
            queue,
            index,
            source_id: 123,
            scrobbled: false,
            output: None,
            duration,
            lyrics,
            lyric_cache,
            show_lyrics: false,
            tab: 0,
            qr: None,
            poll: None,
            startup: true,
            #[cfg(windows)]
            close_dialog: false,
            #[cfg(windows)]
            quitting: false,
            #[cfg(windows)]
            hidden: false,
            focus_search: false,
            edit_categories: false,
            saved_people: cc
                .storage
                .and_then(|s| eframe::get_value(s, "people"))
                .unwrap_or_default(),
            identity_id: String::new(),
            alias: String::new(),
            login_identity: String::new(),
            login_password: String::new(),
            login_phone: false,
            login_country_code: "86".into(),
            lastfm_key,
            lastfm_token: String::new(),
            mine_tab: 0,
            editing_playlist: String::new(),
            edit_playlist_id: None,
            edit_playlist_name: String::new(),
            edit_playlist_description: String::new(),
            edit_playlist_tags: String::new(),
            delete_playlist_confirm: None,
            library_query: String::new(),
            playlist_query: String::new(),
            change_busy: false,
            favorite_ids: None,
        }
    }
    fn task(
        &self,
        ctx: &Context,
        job: Job,
        id: u64,
        f: impl FnOnce(Api) -> Result<Payload, String> + Send + 'static,
    ) {
        let (api, tx, ctx) = (self.api.clone(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = f(api);
            let _ = tx.send(Event(job, id, result));
            ctx.request_repaint();
        });
    }
    fn page(&self) -> Page {
        self.history[self.at].clone()
    }
    fn key(&self) -> String {
        format!(
            "{}:{}",
            self.scope,
            serde_json::to_string(&self.page()).unwrap()
        )
    }
    fn go(&mut self, ctx: &Context, page: Page) {
        if self.page() != page {
            self.playlist_query.clear();
            self.history.truncate(self.at + 1);
            self.history.push(page);
            self.at += 1;
        }
        self.show_lyrics = false;
        self.load(ctx, false, false);
    }
    fn load(&mut self, ctx: &Context, more: bool, force: bool) {
        #[cfg(windows)]
        {
            self.video = None;
        }
        self.page_id += 1;
        self.loading = false;
        self.status.clear();
        let page = self.page();
        let key = self.key();
        let persistent = self.can_save(&page);
        if !more && !persistent {
            self.content = Content::default();
        } else if !more {
            self.content = self.cache.get(&key).cloned().unwrap_or_default();
        }
        if matches!(page, Page::Queue | Page::Settings | Page::People) || self.prefs.offline {
            return;
        }
        if !more
            && !force
            && persistent
            && !matches!(page, Page::Profile(..))
            && self
                .fresh
                .get(&key)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1800))
        {
            return;
        }
        if matches!(page, Page::Mine | Page::LikedSongs | Page::Cloud | Page::FollowedArtists)
            && self.session.is_empty()
        {
            return;
        }
        if let Page::Video(id, _) = page {
            self.loading = true;
            self.task(ctx, Job::Page, self.page_id, move |a| {
                a.mv_url(id).map(Payload::Video)
            });
            return;
        }
        let old = self.content.clone();
        self.loading = true;
        self.task(ctx, Job::Page, self.page_id, move |api| {
            let mut c = if more { old } else { Content::default() };
            match page {
                Page::Explore(cat) => {
                    let list =
                        api.explore(&cat, c.offset, c.covers.last().map_or(0, |p| p.update_time))?;
                    c.offset += list.len();
                    c.more = list.len() == 30 && !matches!(cat.as_str(), "推荐歌单" | "排行榜");
                    for p in list {
                        if !c.covers.iter().any(|v| v.id == p.id) {
                            c.covers.push(p);
                        }
                    }
                }
                Page::NewAlbums => {
                    let list = api.new_albums(c.offset)?;
                    c.more = list.len() == 100;
                    c.offset += list.len();
                    c.covers.extend(list);
                }
                Page::Playlist(p) => {
                    if !more {
                        let (songs, ids, collection) = api.playlist(p.id)?;
                        c.ids = ids;
                        c.songs = songs;
                        c.collection = collection;
                        c.songs.truncate(50);
                        c.offset = c.ids.len().min(50);
                    } else {
                        let end = (c.offset + 50).min(c.ids.len());
                        let batch = api.details(&c.ids[c.offset..end])?;
                        c.songs.extend(batch);
                        c.offset = end;
                    }
                    c.more = c.offset < c.ids.len();
                }
                Page::Mine => {
                    let me = api.me()?;
                    c.favorites = api.favorite_ids(me.id).ok();
                    c.covers = api.user_playlists(me.id)?;
                    c.person = Some(me);
                }
                Page::LikedSongs => {
                    if !more {
                        let me = api.me()?;
                        c.ids = api.favorite_ids(me.id)?;
                    }
                    if c.offset < c.ids.len() {
                        let end = (c.offset + 50).min(c.ids.len());
                        c.songs.extend(api.details(&c.ids[c.offset..end])?);
                        c.offset = end;
                    }
                    c.more = c.offset < c.ids.len();
                }
                Page::Cloud => {
                    let (tracks, more) = api.cloud(c.offset)?;
                    c.offset += tracks.len();
                    c.songs.extend(tracks);
                    c.more = more;
                }
                Page::Albums => c.covers = api.albums()?,
                Page::FollowedArtists => c.covers = api.followed_artists()?,
                Page::Profile(id, section) => {
                    if !more {
                        c.person = Some(api.person(id)?);
                    }
                    match section {
                        Section::Created | Section::Saved => {
                            c.covers = api
                                .user_playlists(id)?
                                .into_iter()
                                .filter(|p| (p.owner == id) == (section == Section::Created))
                                .collect();
                        }
                        Section::Week | Section::All => {
                            c.songs = api.rankings(id, section == Section::All)?
                        }
                        Section::Follows | Section::Fans => {
                            let list = api.follows(id, section == Section::Fans, c.offset)?;
                            c.more = list.len() == 30;
                            c.offset += list.len();
                            for p in list {
                                if !c.people.iter().any(|v| v.id == p.id) {
                                    c.people.push(p);
                                }
                            }
                        }
                        Section::Activity => {
                            let (list, has_more, cursor) =
                                api.activity(id, if more { c.cursor } else { -1 })?;
                            c.more = has_more && cursor >= 0 && (!more || cursor != c.cursor);
                            c.cursor = cursor;
                            for item in list {
                                if let Some(v) = c.events.iter_mut().find(|v| v.id == item.id) {
                                    *v = item;
                                } else {
                                    c.events.push(item);
                                }
                            }
                        }
                    }
                }
                Page::Search(s) => c.songs = api.search(&s)?,
                Page::SearchCards(s, k) => c.covers = api.search_cards(&s, k)?,
                Page::Album(p) => {
                    let (songs, details) = api.album_with_details(p.id)?;
                    c.songs = songs;
                    c.collection = details;
                }
                Page::Artist(p) => {
                    let (songs, artist) = api.artist(p.id)?;
                    c.songs = songs;
                    c.collection = Some(artist);
                }
                Page::ArtistAlbums(p) => {
                    let list = api.artist_albums(p.id, c.offset)?;
                    c.more = list.len() == 50;
                    c.offset += list.len();
                    c.covers.extend(list);
                }
                Page::ArtistVideos(p) => {
                    let list = api.artist_videos(p.id, c.offset)?;
                    c.more = list.len() == 50;
                    c.offset += list.len();
                    c.covers.extend(list);
                }
                Page::Daily => c.songs = api.daily()?,
                Page::Fm => c.songs = api.fm()?,
                _ => {}
            }
            Ok(Payload::Page(c))
        });
    }
    fn play(&mut self, ctx: &Context, index: usize) {
        let Some(song) = self.queue.get(index).cloned() else {
            return;
        };
        self.scrobble(ctx, false);
        self.scrobbled = false;
        self.index = index;
        self.audio_id += 1;
        self.pending_audio = true;
        self.status.clear();
        self.lyrics = self
            .lyric_cache
            .get(&(self.scope, song.id))
            .map_or_else(Vec::new, |s| s.lines(self.prefs.lyric_mode));
        self.duration = song.seconds;
        if let Some(out) = &mut self.output {
            out.sink.take();
        }
        let (scope, q, cache, offline) = (
            self.scope,
            self.prefs.quality.clone(),
            self.prefs.cache,
            self.prefs.offline,
        );
        let epoch = player::epoch();
        let limit = self.prefs.cache_mb.saturating_mul(1024 * 1024);
        self.task(ctx, Job::Audio, self.audio_id, move |api| {
            player::load(&api, scope, song.id, &q, cache, offline, epoch, limit).map(Payload::Audio)
        });
        if !offline {
            self.task(ctx, Job::Lyrics, self.audio_id, move |api| {
                api.lyrics(song.id).map(Payload::Lyrics)
            });
        }
    }
    fn advance(&mut self, ctx: &Context, delta: isize, ended: bool) {
        if matches!(self.page(), Page::Video(..)) {
            return;
        }
        self.scrobble(ctx, ended);
        let n = self.queue.len();
        if n == 0 {
            return;
        }
        let next = if ended && self.prefs.repeat == 2 {
            self.index
        } else if self.prefs.shuffle && n > 1 {
            (self.index + rand::thread_rng().gen_range(1..n)) % n
        } else {
            if ended && self.index + 1 == n && self.prefs.repeat == 0 {
                return;
            }
            (self.index as isize + delta).rem_euclid(n as isize) as usize
        };
        self.play(ctx, next);
    }
    fn scrobble(&mut self, ctx: &Context, completed: bool) {
        if self.scrobbled || self.prefs.offline {
            return;
        }
        let netease = !self.session.is_empty();
        let lastfm_key = self.lastfm_key.clone();
        if !netease && lastfm_key.is_empty() {
            return;
        }
        let Some(song) = self.queue.get(self.index).cloned() else {
            return;
        };
        let seconds = if completed {
            self.duration.max(0.) as u64
        } else {
            self.position().max(0.) as u64
        };
        if seconds == 0 {
            return;
        }
        self.scrobbled = true;
        let source_id = self.source_id;
        let duration = self.duration.max(0.) as u64;
        self.task(ctx, Job::Scrobble, self.scope, move |api| {
            if netease {
                let _ = api.scrobble(song.id, source_id, seconds);
            }
            if !lastfm_key.is_empty()
                && (seconds >= 240 || (duration > 0 && seconds >= duration / 2))
            {
                let _ = api.lastfm_scrobble(&lastfm_key, &song, seconds);
            }
            Ok(Payload::Scrobbled)
        });
    }
    fn upload_dropped_files(&mut self, ctx: &Context) {
        if self.page() != Page::Cloud
            || self.change_busy
            || self.prefs.offline
            || self.session.is_empty()
        {
            return;
        }
        let files = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect::<Vec<_>>()
        });
        self.queue_cloud_uploads(ctx, files);
    }
    fn queue_cloud_uploads(&mut self, ctx: &Context, files: Vec<std::path::PathBuf>) {
        if files.is_empty()
            || self.page() != Page::Cloud
            || self.change_busy
            || self.prefs.offline
            || self.session.is_empty()
        {
            return;
        }
        self.status = format!("正在上传 {} 个文件到云盘…", files.len());
        self.change(ctx, move |api| {
            for path in files {
                api.cloud_upload(&path)?;
            }
            Ok(Payload::Changed(None))
        });
    }
    fn source_for_page(&self) -> u64 {
        match self.page() {
            Page::Playlist(p) | Page::Album(p) => p.id,
            Page::Artist(p) | Page::ArtistAlbums(p) | Page::ArtistVideos(p) => p.id,
            _ => 0,
        }
    }
    fn toggle(&mut self, ctx: &Context) {
        #[cfg(windows)]
        if matches!(self.page(), Page::Video(..)) {
            if let Some(v) = &self.video {
                if let Err(e) = v.toggle() {
                    self.status = e.to_string();
                }
            }
            return;
        }

        if let Some(s) = self
            .output
            .as_ref()
            .and_then(|o| o.sink.as_ref())
            .filter(|s| !s.empty())
        {
            if s.is_paused() {
                s.play();
            } else {
                s.pause();
            }
        } else if !self.pending_audio {
            self.play(ctx, self.index);
        }
    }
    fn switch_account(&mut self, ctx: &Context, base: String, cookie: String) {
        match Api::new(&base, cookie.clone()) {
            Ok(api) => {
                #[cfg(windows)]
                if let Err(e) = crate::desktop::persist(&base, &cookie) {
                    self.status = format!("无法更新 Windows 凭据：{e}");
                    return;
                }
                if let Some((_, job)) = &self.manual {
                    job.cancel();
                }
                self.manual_status.clear();
                self.library_query.clear();
                self.playlist_query.clear();
                self.editing_playlist.clear();
                self.favorite_ids = None;
                self.change_busy = false;
                player::cancel_writes();
                self.api = api;
                self.session = cookie;
                self.prefs.base = base;
                self.scope = player::scope(&self.prefs.base, &self.session);
                self.login_id += 1;
                self.audio_id += 1;
                self.pending_audio = false;
                self.qr = None;
                self.poll = None;
                self.output = None;
                self.queue.clear();
                self.lyrics.clear();
                self.index = 0;
                self.load(ctx, false, true);
            }
            Err(e) => self.status = e,
        }
    }
    fn events(&mut self, ctx: &Context) {
        while let Ok(Event(job, id, r)) = self.rx.try_recv() {
            let expected = match job {
                Job::Page => self.page_id,
                Job::Audio | Job::Lyrics => self.audio_id,
                Job::Login => self.login_id,
                Job::Change => self.scope,
                Job::Scrobble => self.scope,
                Job::LastFm => self.scope,
            };
            if expected != id {
                continue;
            }
            if job == Job::Change {
                self.change_busy = false;
            }
            if job == Job::Page {
                self.loading = false;
            }
            if job == Job::Audio {
                self.pending_audio = false;
            }
            match r {
                Ok(Payload::Video(url)) => {
                    #[cfg(windows)]
                    if let Some(parent) = self.parent {
                        match crate::video::Video::open(parent, &url, self.prefs.volume) {
                            Ok(video) => {
                                self.audio_id += 1;
                                self.pending_audio = false;
                                if let Some(s) = self.output.as_ref().and_then(|o| o.sink.as_ref())
                                {
                                    s.pause();
                                }
                                self.video = Some(video);
                            }
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = url;
                        self.status = "MV 播放需要 Windows".into();
                    }
                }
                Ok(Payload::Exported(msg)) => self.status = msg,
                Ok(Payload::LastFm(name, key)) => {
                    #[cfg(windows)]
                    let persisted: std::result::Result<(), String> =
                        crate::desktop::persist("last.fm", &key);
                    #[cfg(not(windows))]
                    let persisted: std::result::Result<(), String> = Ok(());
                    match persisted {
                        Ok(()) => {
                            self.lastfm_key = key;
                            self.prefs.lastfm_name = name;
                            self.lastfm_token.clear();
                            self.status = "Last.fm 已连接".into();
                        }
                        Err(e) => self.status = format!("无法安全保存 Last.fm 会话：{e}"),
                    }
                }
                Ok(Payload::Scrobbled) => {}
                Ok(Payload::PlaySongs(source, start, songs)) => {
                    if songs.is_empty() {
                        self.status = "歌单中没有可播放的歌曲".into();
                    } else {
                        self.queue = songs;
                        self.play(ctx, start.min(self.queue.len() - 1));
                        self.source_id = source;
                    }
                }
                Ok(Payload::CollectionSubscription(id, album, subscribed)) => {
                    let mut saved_album = None;
                    if let Some(page) = self.history.get_mut(self.at) {
                        match page {
                            Page::Album(p) if album && p.id == id => {
                                p.subscribed = subscribed;
                                saved_album = Some(p.clone());
                            }
                            Page::Playlist(p) if !album && p.id == id => {
                                p.subscribed = subscribed
                            }
                            _ => {}
                        }
                    }
                    if let Some(collection) = &mut self.content.collection {
                        collection.subscribed = subscribed;
                    }
                    if album {
                        if let Some(collection) = saved_album {
                            let key = format!(
                                "{}:{}",
                                self.scope,
                                serde_json::to_string(&Page::Albums).unwrap()
                            );
                            let albums = self.cache.entry(key).or_default();
                            if subscribed {
                                if !albums.covers.iter().any(|item| item.id == id) {
                                    albums.covers.push(collection);
                                }
                            } else {
                                albums.covers.retain(|item| item.id != id);
                            }
                        }
                    }
                    self.fresh.clear();
                    self.load(ctx, false, true);
                    self.status = if subscribed {
                        "已收藏".into()
                    } else {
                        "已取消收藏".into()
                    };
                }
                Ok(Payload::ArtistSubscription(id, subscribed)) => {
                    if let Some(page) = self.history.get_mut(self.at) {
                        match page {
                            Page::Artist(p) | Page::ArtistAlbums(p) | Page::ArtistVideos(p)
                                if p.id == id => p.subscribed = subscribed,
                            _ => {}
                        }
                    }
                    if let Some(artist) = &mut self.content.collection {
                        artist.subscribed = subscribed;
                    }
                    self.fresh.clear();
                    self.load(ctx, false, true);
                    self.status = if subscribed { "已关注歌手" } else { "已取消关注" }.into();
                }
                Ok(Payload::TrackRemoved(playlist, song)) => {
                    if matches!(self.page(), Page::Playlist(p) if p.id == playlist) {
                        self.content.songs.retain(|item| item.id != song);
                        self.content.ids.retain(|id| *id != song);
                        self.content.offset = self.content.offset.min(self.content.ids.len());
                        self.content.more = self.content.offset < self.content.ids.len();
                        let key = self.key();
                        if let Some(cached) = self.cache.get_mut(&key) {
                            cached.songs.retain(|item| item.id != song);
                            cached.ids.retain(|id| *id != song);
                            cached.offset = cached.offset.min(cached.ids.len());
                            cached.more = cached.offset < cached.ids.len();
                        }
                    }
                    self.fresh.clear();
                    self.load(ctx, false, true);
                    self.status = "已从歌单移除".into();
                }
                Ok(Payload::PlaylistDeleted(id)) => {
                    let mine_key = format!("{}:{}", self.scope, serde_json::to_string(&Page::Mine).unwrap());
                    if let Some(mine) = self.cache.get_mut(&mine_key) {
                        mine.covers.retain(|collection| collection.id != id);
                    }
                    self.fresh.remove(&mine_key);
                    self.delete_playlist_confirm = None;
                    self.go(ctx, Page::Mine);
                    self.status = "歌单已删除".into();
                }
                Ok(Payload::PlaylistUpdated(id, name, description, tags)) => {
                    let old_key = self.key();
                    if let Some(Page::Playlist(collection)) = self.history.get_mut(self.at) {
                        if collection.id == id {
                            collection.title.clone_from(&name);
                            collection.description.clone_from(&description);
                            collection.tags.clone_from(&tags);
                        }
                    }
                    if let Some(collection) = &mut self.content.collection {
                        if collection.id == id {
                            collection.title.clone_from(&name);
                            collection.description.clone_from(&description);
                            collection.tags.clone_from(&tags);
                        }
                    }
                    let new_key = self.key();
                    if let Some(cached) = self.cache.remove(&old_key) {
                        self.cache.insert(new_key.clone(), cached);
                    }
                    if let Some(cached) = self.cache.get_mut(&new_key) {
                        if let Some(collection) = &mut cached.collection {
                            collection.title.clone_from(&name);
                            collection.description.clone_from(&description);
                            collection.tags.clone_from(&tags);
                        }
                    }
                    if let Some(fresh) = self.fresh.remove(&old_key) {
                        self.fresh.insert(new_key, fresh);
                    }
                    let mine_key = format!("{}:{}", self.scope, serde_json::to_string(&Page::Mine).unwrap());
                    if let Some(mine) = self.cache.get_mut(&mine_key) {
                        if let Some(collection) = mine.covers.iter_mut().find(|item| item.id == id) {
                            collection.title.clone_from(&name);
                            collection.description.clone_from(&description);
                            collection.tags.clone_from(&tags);
                        }
                    }
                    self.edit_playlist_id = None;
                    self.status = "歌单信息已保存".into();
                }
                Ok(Payload::Imported(s)) => {
                    let old_device = self.prefs.device.clone();
                    self.prefs.import_portable(&s.settings);
                    if old_device != self.prefs.device {
                        if let Some(o) = self.output.as_mut() {
                            if o.switch_device(&self.prefs.device, self.prefs.volume)
                                .is_err()
                            {
                                self.prefs.device = old_device;
                            }
                        }
                    }
                    if let Some(people) = s.people {
                        self.saved_people.insert(
                            self.scope,
                            people
                                .into_iter()
                                .filter_map(|p| {
                                    Some(Person {
                                        id: p.id.parse().ok()?,
                                        name: p.name,
                                        alias: p.alias,
                                        ..Default::default()
                                    })
                                })
                                .collect(),
                        );
                    }
                    if let Some(t) = self
                        .queue
                        .get(self.index)
                        .and_then(|s| self.lyric_cache.get(&(self.scope, s.id)))
                    {
                        self.lyrics = t.lines(self.prefs.lyric_mode);
                    }
                    if self.prefs.offline {
                        self.audio_id += 1;
                        self.pending_audio = false;
                        self.login_id += 1;
                        self.poll = None;
                        self.qr = None;
                        player::cancel_writes();
                        ctx.forget_all_images();
                    }
                    self.load(ctx, false, false);
                    self.status = "已恢复云盘设置".into();
                }
                Ok(Payload::Changed(fav)) => {
                    if let (Some((id, like)), Some(ids)) = (fav, &mut self.favorite_ids) {
                        if like {
                            ids.insert(id);
                        } else {
                            ids.remove(&id);
                        }
                    }
                    if let Some((id, false)) = fav.filter(|_| self.page() == Page::LikedSongs) {
                        self.content.ids.retain(|song_id| *song_id != id);
                        self.content.songs.retain(|song| song.id != id);
                        self.content.offset = self.content.offset.saturating_sub(1);
                    }
                    self.fresh.clear();
                    if matches!(self.page(), Page::Mine | Page::Playlist(_) | Page::Cloud) {
                        self.load(ctx, false, true);
                    }
                    self.status = "已保存".into();
                }
                Ok(Payload::Page(mut v)) => {
                    if let Some(ids) = &v.favorites {
                        self.favorite_ids = Some(ids.iter().copied().collect());
                    }
                    if self.can_save(&self.page()) {
                        if let (Some(Page::Artist(page)), Some(artist)) =
                            (self.history.get_mut(self.at), v.collection.as_ref())
                        {
                            page.subscribed = artist.subscribed;
                            page.description = artist.description.clone();
                            page.title.clone_from(&artist.title);
                            page.cover.clone_from(&artist.cover);
                        }
                        if matches!(self.page(), Page::Album(_) | Page::Playlist(_)) {
                            if let Some(old) = self.cache.get(&self.key()) {
                                let known: std::collections::HashSet<_> = v
                                    .ids
                                    .iter()
                                    .copied()
                                    .chain(v.songs.iter().map(|s| s.id))
                                    .collect();
                                for song in &old.songs {
                                    if !known.contains(&song.id) {
                                        player::pin(self.scope, song.id);
                                        v.songs.push(song.clone());
                                    }
                                }
                            }
                        }
                        if matches!(self.page(), Page::Profile(_, Section::Activity)) {
                            if let Some(old) = self.cache.get(&self.key()) {
                                let window = v
                                    .events
                                    .iter()
                                    .map(|a| a.time)
                                    .min()
                                    .zip(v.events.iter().map(|a| a.time).max());
                                for prior in &old.events {
                                    if !v.events.iter().any(|a| a.id == prior.id) {
                                        let mut retained = prior.clone();
                                        if window
                                            .is_some_and(|(lo, hi)| (lo..=hi).contains(&prior.time))
                                        {
                                            retained.missing = true;
                                        }
                                        v.events.push(retained);
                                    }
                                }
                                v.events.sort_by_key(|a| std::cmp::Reverse(a.time));
                            }
                        }
                        self.cache.insert(self.key(), v.clone());
                    }
                    self.fresh.insert(self.key(), Instant::now());
                    self.content = v;
                }
                Ok(Payload::Audio(bytes)) => {
                    let result = (|| {
                        if self.output.is_none() {
                            self.output = Some(Output::new(&self.prefs.device)?);
                        }
                        self.output
                            .as_mut()
                            .unwrap()
                            .start(bytes, self.prefs.volume)
                    })();
                    match result {
                        Ok(d) if d > 0. => {
                            self.duration = d;
                            if !self.lastfm_key.is_empty() {
                                if let Some(mut song) = self.queue.get(self.index).cloned() {
                                    song.seconds = d;
                                    let key = self.lastfm_key.clone();
                                    self.task(ctx, Job::Scrobble, self.scope, move |api| {
                                        let _ = api.lastfm_now_playing(&key, &song);
                                        Ok(Payload::Scrobbled)
                                    });
                                }
                            }
                        }
                        Err(e) => self.status = e,
                        _ => {}
                    }
                }
                Ok(Payload::Lyrics(s)) if !s.original.is_empty() => {
                    self.lyrics = s.lines(self.prefs.lyric_mode);
                    if let Some(song) = self.queue.get(self.index) {
                        self.lyric_cache.insert((self.scope, song.id), s);
                    }
                }
                Ok(Payload::Qr(key, url)) => match qrcode::QrCode::new(url) {
                    Ok(code) => {
                        self.qr = Some((key, code));
                        self.poll = Some(Instant::now() + Duration::from_secs(2));
                    }
                    Err(e) => self.status = e.to_string(),
                },
                Ok(Payload::Login(code, cookie))
                    if matches!(code, 200 | 803) && !cookie.is_empty() =>
                {
                    self.login_password.clear();
                    self.switch_account(ctx, self.prefs.base.clone(), cookie);
                    self.go(ctx, Page::Mine);
                }
                Ok(Payload::Login(code, _)) if matches!(code, 801 | 802) => {
                    self.status = if code == 802 {
                        "请在手机上确认登录"
                    } else {
                        "等待扫码"
                    }
                    .into();
                    self.poll = Some(Instant::now() + Duration::from_secs(2));
                }
                Ok(Payload::Login(..)) => {
                    self.qr = None;
                    self.status = "二维码已失效，请重新获取".into();
                }
                Err(e) if job != Job::Lyrics && job != Job::Scrobble => self.status = e,
                _ => {}
            }
        }
        if self.poll.is_some_and(|t| Instant::now() >= t) {
            self.poll = None;
            if let Some((key, _)) = &self.qr {
                let key = key.clone();
                self.task(ctx, Job::Login, self.login_id, move |a| {
                    a.check(&key).map(|(c, s)| Payload::Login(c, s))
                });
            }
        }
        if self
            .output
            .as_ref()
            .and_then(|o| o.sink.as_ref())
            .is_some_and(|s| s.empty())
        {
            self.output.as_mut().unwrap().sink.take();
            self.advance(ctx, 1, true);
        }
    }
    fn nav(&mut self, ctx: &Context) {
        TopBottomPanel::top("navbar")
            .frame(Frame::new().inner_margin(Margin::symmetric(32, 10)).fill(ctx.style().visuals.panel_fill))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled_ui(self.at > 0, |ui| icon_button(ui, 9, "后退", 20., false))
                        .inner
                        .clicked()
                    {
                        self.at -= 1;
                        self.show_lyrics = false;
                        self.load(ctx, false, false);
                    }
                    if ui
                        .add_enabled_ui(self.at + 1 < self.history.len(), |ui| {
                            icon_button(ui, 10, "前进", 20., false)
                        })
                        .inner
                        .clicked()
                    {
                        self.at += 1;
                        self.show_lyrics = false;
                        self.load(ctx, false, false);
                    }
                    ui.separator();
                        if ui.selectable_label(matches!(self.page(), Page::Explore(_)), "发现").clicked() {
                        self.go(ctx, Page::Explore("全部".into()));
                    }
                        if ui.selectable_label(matches!(self.page(), Page::NewAlbums), "新专辑").clicked() {
                            self.go(ctx, Page::NewAlbums);
                        }
                    if ui.selectable_label(matches!(self.page(), Page::Mine | Page::LikedSongs | Page::Cloud | Page::Profile(..) | Page::Albums | Page::FollowedArtists | Page::People | Page::Playlist(_) | Page::Album(_)), "音乐库").clicked() {
                        self.go(ctx, Page::Mine);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, 11, "设置", 22., matches!(self.page(), Page::Settings)).clicked() {
                            self.go(ctx, Page::Settings);
                        }
                        ui.label(RichText::new("YesPlayMusic").weak().size(13.));
                    });
                });
            });
    }
    fn covers(&mut self, ui: &mut Ui, ctx: &Context) {
        let cols = (ui.available_width() / 212.).floor().clamp(2., 6.) as usize;
        let w = (ui.available_width() - 16. * (cols - 1) as f32) / cols as f32;
        let play_kind = match self.page() {
            Page::Explore(_) | Page::Mine | Page::Profile(_, Section::Created | Section::Saved) => {
                Some(false)
            }
            Page::NewAlbums | Page::Albums | Page::ArtistAlbums(_) => Some(true),
            _ => None,
        };
        let mut open = None;
        let mut play_collection = None;
        for row in self.content.covers.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.;
                for p in row {
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        if cover(ui, &p.cover, vec2(w, w), !self.prefs.offline).clicked() {
                            open = Some(p.clone());
                        }
                        if ui
                            .add(
                                Label::new(RichText::new(&p.title).strong().size(16.))
                                    .wrap()
                                    .sense(Sense::click()),
                            )
                            .clicked()
                        {
                            open = Some(p.clone());
                        }
                        if self.prefs.song_subtitle && !p.subtitle.is_empty() {
                            ui.small(RichText::new(&p.subtitle).weak());
                        }
                        if self.prefs.show_play_counts && p.play_count > 0 {
                            ui.small(format!("{} 次播放", compact_count(p.play_count)));
                        }
                        if play_kind.is_some()
                            && self.prefs.cover_play_button
                            && ui.small_button("▶ 播放").clicked()
                        {
                            play_collection = Some((p.clone(), play_kind.unwrap_or_default()));
                        }
                    });
                }
            });
            ui.add_space(14.);
        }
        if let Some(p) = open {
            self.go(
                ctx,
                match self.page() {
                    Page::SearchCards(_, 10)
                    | Page::Albums
                    | Page::NewAlbums
                    | Page::ArtistAlbums(_) => Page::Album(p),
                    Page::SearchCards(_, 100) => Page::Artist(p),
                    Page::FollowedArtists => Page::Artist(p),
                    Page::SearchCards(_, 1004) | Page::ArtistVideos(_) => {
                        Page::Video(p.id, p.title)
                    }
                    _ => Page::Playlist(p),
                },
            );
        }
        if let Some((collection, album)) = play_collection {
            self.play_collection(ctx, collection, album, 0);
        }
    }
    fn play_collection(&mut self, ctx: &Context, collection: Collection, album: bool, start: usize) {
        let target = if album {
            Page::Album(collection.clone())
        } else {
            Page::Playlist(collection.clone())
        };
        let key = format!("{}:{}", self.scope, serde_json::to_string(&target).unwrap());
        if let Some(songs) = self
            .cache
            .get(&key)
            .filter(|content| !content.more)
            .map(|content| content.songs.clone())
            .filter(|songs| !songs.is_empty())
        {
            self.queue = songs;
            self.play(ctx, start.min(self.queue.len() - 1));
            self.source_id = collection.id;
            return;
        }
        if self.prefs.offline {
            self.status = "完整歌单尚未缓存，联网后可播放".into();
            return;
        }
        let id = collection.id;
        self.page_id += 1;
        self.loading = true;
        self.status = if album {
            "正在读取专辑…".into()
        } else {
            "正在读取歌单…".into()
        };
        self.task(ctx, Job::Page, self.page_id, move |api| {
            let (mut songs, ids, mut offset) = if album {
                (api.album(id)?, Vec::new(), 0)
            } else {
                let (songs, ids, _) = api.playlist(id)?;
                let offset = ids.len().min(50);
                (songs, ids, offset)
            };
            while offset < ids.len() {
                let end = (offset + 50).min(ids.len());
                songs.extend(api.details(&ids[offset..end])?);
                offset = end;
            }
            Ok(Payload::PlaySongs(id, start, songs))
        });
    }
    fn change(
        &mut self,
        ctx: &Context,
        f: impl FnOnce(Api) -> Result<Payload, String> + Send + 'static,
    ) {
        if self.change_busy || self.prefs.offline || self.session.is_empty() {
            return;
        }
        self.change_busy = true;
        self.task(ctx, Job::Change, self.scope, f);
    }
    fn songs(&mut self, ui: &mut Ui, ctx: &Context) {
        let queue = self.page() == Page::Queue;
        let search_tracks = !queue
            && matches!(self.page(), Page::Playlist(_) | Page::Album(_));
        if search_tracks {
            ui.add_sized(
                [320., 32.],
                TextEdit::singleline(&mut self.playlist_query).hint_text("在列表中搜索歌曲"),
            );
        }
        let query = if search_tracks {
            self.playlist_query.trim().to_lowercase()
        } else {
            String::new()
        };
        let songs = if queue {
            &self.queue
        } else {
            &self.content.songs
        };
        let visible_songs = songs
            .iter()
            .enumerate()
            .filter(|(_, song)| {
                query.is_empty()
                    || [song.title.as_str(), song.artist.as_str(), song.album.as_str()]
                        .into_iter()
                        .any(|part| part.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        let mut play = None;
        let mut play_collection = None;
        let mut navigate = None;
        let mut enqueue = None;
        let mut remove = None;
        let mut cloud_delete = None;
        let mut fav = None;
        let mut add = None;
        let mut remove_playlist_track = None;
        let mut clear_upcoming = false;
        let mine = self.cache.get(&format!(
            "{}:{}",
            self.scope,
            serde_json::to_string(&Page::Mine).unwrap()
        ));
        let owned = mine
            .and_then(|c| {
                c.person.as_ref().map(|p| {
                    c.covers
                        .iter()
                        .filter(|a| a.owner == p.id && !a.liked)
                        .collect::<Vec<_>>()
                })
            })
            .unwrap_or_default();
        let mine_id = mine.and_then(|content| content.person.as_ref().map(|person| person.id));
        let editable_playlist = match self.page() {
            Page::Playlist(collection) if Some(collection.owner) == mine_id => Some(collection.id),
            _ => None,
        };
        if queue {
            ui.horizontal(|ui| {
                ui.heading("播放队列");
                if self.index + 1 < self.queue.len() && ui.button("清空后续曲目").clicked() {
                    clear_upcoming = true;
                }
            });
        }
        if !queue && !songs.is_empty() && ui.button("▶  播放全部").clicked() {
            match self.page() {
                Page::Playlist(collection) => play_collection = Some((collection, false, 0)),
                Page::Album(collection) => play_collection = Some((collection, true, 0)),
                _ => play = Some(0),
            }
        }
        ui.add_space(8.);
        if search_tracks && !query.is_empty() && visible_songs.is_empty() {
            ui.label("没有匹配的歌曲");
        }
        for (i, song) in visible_songs {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.add_sized([36., 44.], Label::new(format!("{:02}", i + 1)));
                    let w = ui.available_width();
                    ui.allocate_ui_with_layout(
                        vec2(w * 0.42, 42.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            if ui
                                .add(
                                    Label::new(RichText::new(&song.title).size(17.).strong())
                                        .truncate()
                                        .sense(Sense::click()),
                                )
                                .clicked()
                            {
                                match self.page() {
                                    Page::Playlist(collection) => {
                                        play_collection = Some((collection, false, i))
                                    }
                                    Page::Album(collection) => {
                                        play_collection = Some((collection, true, i))
                                    }
                                    _ => play = Some(i),
                                }
                            }
                            ui.horizontal_wrapped(|ui| {
                                if song.artists.is_empty() {
                                    ui.small(&song.artist);
                                } else {
                                    for a in &song.artists {
                                        if ui.small_button(&a.title).clicked() {
                                            navigate = Some(Page::Artist(a.clone()));
                                        }
                                    }
                                }
                            });
                        },
                    );
                    if ui
                        .add_sized(
                            [w * 0.28, 32.],
                            Label::new(&song.album).truncate().sense(Sense::click()),
                        )
                        .clicked()
                    {
                        if let Some(a) = &song.record {
                            navigate = Some(Page::Album(a.clone()));
                        }
                    }
                    ui.label(time(song.seconds));
                    ui.menu_button("···", |ui| {
                        if song.mv > 0 && ui.button("观看 MV").clicked() {
                            navigate = Some(Page::Video(song.mv, song.title.clone()));
                            ui.close_menu();
                        }
                        if !self.session.is_empty() && !self.prefs.offline && !self.change_busy {
                            if let Some(ids) = &self.favorite_ids {
                                let liked = ids.contains(&song.id);
                                if ui
                                    .button(if liked {
                                        "取消喜欢"
                                    } else {
                                        "喜欢歌曲"
                                    })
                                    .clicked()
                                {
                                    fav = Some((song.id, !liked));
                                    ui.close_menu();
                                }
                            }
                            ui.menu_button("添加到歌单", |ui| {
                                for p in &owned {
                                    if ui.button(&p.title).clicked() {
                                        add = Some((p.id, song.id));
                                        ui.close_menu();
                                    }
                                }
                            });
                            if let Some(playlist) = editable_playlist {
                                if ui.button("从当前歌单移除").clicked() {
                                    remove_playlist_track = Some((playlist, song.id));
                                    ui.close_menu();
                                }
                            }
                        }
                        if !queue && ui.button("下一首播放").clicked() {
                            enqueue = Some((song.clone(), true));
                            ui.close_menu();
                        }
                        if !queue && ui.button("加入队列").clicked() {
                            enqueue = Some((song.clone(), false));
                            ui.close_menu();
                        }
                        if matches!(self.page(), Page::Cloud)
                            && !self.change_busy
                            && !self.prefs.offline
                            && ui.button("从云盘删除").clicked()
                        {
                            cloud_delete = Some(song.id);
                            ui.close_menu();
                        }
                        if queue && ui.button("移出队列").clicked() {
                            remove = Some(i);
                            ui.close_menu();
                        }
                    });
                });
            });
        }
        if let Some((id, like)) = fav {
            self.change(ctx, move |a| {
                a.favorite(id, like)?;
                Ok(Payload::Changed(Some((id, like))))
            });
        }
        if let Some((p, id)) = add {
            self.change(ctx, move |api| {
                api.add_track(p, id)?;
                Ok(Payload::Changed(None))
            });
        }
        if let Some((playlist, song)) = remove_playlist_track {
            self.change(ctx, move |api| {
                api.remove_track(playlist, song)?;
                Ok(Payload::TrackRemoved(playlist, song))
            });
        }
        if let Some(id) = cloud_delete {
            self.change(ctx, move |api| {
                api.cloud_delete(id)?;
                Ok(Payload::Changed(None))
            });
        }
        if let Some(p) = navigate {
            self.go(ctx, p);
            return;
        }
        if let Some((song, next)) = enqueue {
            let i = if next {
                (self.index + 1).min(self.queue.len())
            } else {
                self.queue.len()
            };
            self.queue.insert(i, song);
        }
        if let Some(i) = remove {
            self.queue.remove(i);
            if i == self.index {
                self.audio_id += 1;
                self.pending_audio = false;
                self.output = None;
                self.lyrics.clear();
                if !self.queue.is_empty() {
                    self.play(ctx, i.min(self.queue.len() - 1));
                } else {
                    self.index = 0;
                    self.duration = 0.;
                }
            } else if i < self.index {
                self.index -= 1;
            }
        }
        if clear_upcoming {
            self.queue.truncate(self.index.saturating_add(1));
        }
        if let Some((collection, album, start)) = play_collection {
            self.play_collection(ctx, collection, album, start);
        } else if let Some(i) = play {
            if !queue {
                self.scrobble(ctx, false);
                self.source_id = self.source_for_page();
                self.queue = self.content.songs.clone();
            }
            self.play(ctx, i);
        }
    }
    fn body(&mut self, ui: &mut Ui, ctx: &Context) {
        let page = self.page();
        match &page {
            Page::Explore(cat) => {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("发现").size(36.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let r = ui.add_sized(
                            [220., 32.],
                            TextEdit::singleline(&mut self.search).hint_text("搜索"),
                        );
                        if self.focus_search {
                            r.request_focus();
                            self.focus_search = false;
                        }
                        if r.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter))
                            && !self.search.trim().is_empty()
                        {
                            self.go(ctx, Page::Search(self.search.trim().into()));
                        }
                    });
                });
                ui.add_space(18.);
                if cat == "全部" {
                    let w = (ui.available_width() - 16.) / 2.;
                    ui.horizontal(|ui| {
                        if feature(
                            ui,
                            w,
                            "每日推荐",
                            Color32::from_rgb(105, 67, 83),
                            Some("https://p2.music.126.net/0-Ybpa8FrDfRgKYCTJD8Xg==/109951164796696795.jpg?param=1024y1024"),
                            !self.prefs.offline,
                        ) {
                            self.go(ctx, Page::Daily);
                        }
                        if feature(ui, w, "私人 FM", Color32::from_rgb(56, 81, 87), None, false) {
                            self.go(ctx, Page::Fm);
                        }
                    });
                    ui.add_space(18.);
                }
                ui.horizontal_wrapped(|ui| {
                    for label in self.prefs.categories.clone() {
                        if ui.selectable_label(!self.edit_categories && cat == &label, &label).clicked() {
                            self.edit_categories = false;
                            self.go(ctx, Page::Explore(label));
                        }
                    }
                    if ui.selectable_label(self.edit_categories, "···").on_hover_text("编辑歌单分类").clicked() {
                        self.edit_categories = !self.edit_categories;
                    }
                });
                if self.edit_categories {
                    ui.group(|ui| {
                        for &(group, names) in crate::categories::GROUPS {
                            if group == "static" { continue; }
                            ui.label(RichText::new(group).strong());
                            ui.horizontal_wrapped(|ui| {
                                for &name in names {
                                    let enabled = self.prefs.categories.iter().any(|s| s == name);
                                    if ui.selectable_label(enabled, name).clicked() {
                                        if enabled {
                                            self.prefs.categories.retain(|s| s != name);
                                        } else {
                                            self.prefs.categories.push(name.to_owned());
                                        }
                                    }
                                }
                            });
                        }
                    });
                }
                ui.add_space(18.);
                self.covers(ui, ctx);
            }
            Page::Mine => {
                let person = self.content.person.clone();
                self.identity_header(ctx, ui, person.as_ref());
                if self.session.is_empty() {
                    if ui.button("扫码登录").clicked() {
                        self.tab = 3;
                        self.go(ctx, Page::Settings);
                    }
                } else if let Some(person) = person {
                    if ui.button("喜欢的音乐").clicked() {
                        self.go(ctx, Page::LikedSongs);
                    }
                    if ui.button("云盘").clicked() {
                        self.go(ctx, Page::Cloud);
                    }
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.editing_playlist)
                                .hint_text("新歌单名称"),
                        );
                        if ui
                            .add_enabled(
                                !self.editing_playlist.trim().is_empty()
                                    && !self.change_busy
                                    && !self.prefs.offline,
                                Button::new("创建歌单"),
                            )
                            .clicked()
                        {
                            let name = self.editing_playlist.trim().to_owned();
                            self.change(ctx, move |api| {
                                api.create_playlist(&name)?;
                                Ok(Payload::Changed(None))
                            });
                        }
                    });
                    ui.horizontal(|ui| {
                        for (i, label) in ["创建", "收藏"].into_iter().enumerate() {
                            ui.selectable_value(&mut self.mine_tab, i, label);
                        }
                        if ui.button("专辑").clicked() {
                            self.go(ctx, Page::Albums);
                        }
                        if ui.button("关注的歌手").clicked() {
                            self.go(ctx, Page::FollowedArtists);
                        }
                        for (section, label) in [
                            (Section::Activity, "动态"),
                            (Section::Follows, "关注"),
                            (Section::Week, "排行"),
                        ] {
                            if ui.button(label).clicked() {
                                self.go(ctx, Page::Profile(person.id, section));
                            }
                        }
                    });
                    ui.add(
                        TextEdit::singleline(&mut self.library_query).hint_text("搜索本地音乐库"),
                    );
                    if !self.library_query.trim().is_empty() {
                        self.library_results(ui, ctx, person.id);
                        return;
                    }
                    let saved = std::mem::take(&mut self.content.covers);
                    self.content.covers = saved
                        .iter()
                        .filter(|p| (p.owner == person.id) == (self.mine_tab == 0))
                        .cloned()
                        .collect();
                    self.covers(ui, ctx);
                    if self.page() == Page::Mine {
                        self.content.covers = saved;
                    }
                }
            }
            Page::People => self.manage_people(ui, ctx),
            Page::NewAlbums => {
                ui.heading(RichText::new("新专辑").size(36.).strong());
                ui.add_space(18.);
                self.covers(ui, ctx);
            }
            Page::LikedSongs => {
                ui.heading(RichText::new("喜欢的音乐").size(36.).strong());
                ui.add_space(18.);
                if self.session.is_empty() {
                    ui.label("登录后查看喜欢的音乐");
                    if ui.button("扫码登录").clicked() {
                        self.tab = 3;
                        self.go(ctx, Page::Settings);
                    }
                } else {
                    self.songs(ui, ctx);
                }
            }
            Page::Cloud => {
                ui.heading(RichText::new("云盘").size(36.).strong());
                ui.add_space(18.);
                #[cfg(windows)]
                ui.add_enabled_ui(
                    !self.session.is_empty() && !self.prefs.offline && !self.change_busy,
                    |ui| {
                        if ui.button("上传歌曲").clicked() {
                            match crate::desktop::select_audio_files() {
                                Ok(files) => self.queue_cloud_uploads(ctx, files),
                                Err(error) => self.status = error,
                            }
                        }
                    },
                );
                ui.label("将本地音频文件拖放到窗口中上传（单个文件最大 512 MiB）。");
                self.songs(ui, ctx);
            }
            Page::Albums => {
                ui.heading("收藏专辑");
                self.covers(ui, ctx);
            }
            Page::FollowedArtists => {
                ui.heading(RichText::new("关注的歌手").size(36.).strong());
                if self.session.is_empty() {
                    ui.label("登录后查看关注的歌手");
                } else if self.content.covers.is_empty() && self.prefs.offline {
                    ui.label("尚无离线缓存的歌手列表");
                } else {
                    self.covers(ui, ctx);
                }
            }
            Page::Profile(id, section) => {
                let person = self.content.person.clone();
                self.identity_header(ctx, ui, person.as_ref());
                ui.horizontal_wrapped(|ui| {
                    for (s, n) in [
                        (Section::Activity, "动态"),
                        (Section::Week, "周排行"),
                        (Section::All, "累计排行"),
                        (Section::Follows, "关注"),
                        (Section::Fans, "粉丝"),
                        (Section::Created, "创建"),
                        (Section::Saved, "收藏"),
                    ] {
                        if ui.selectable_label(*section == s, n).clicked() {
                            self.go(ctx, Page::Profile(*id, s));
                        }
                    }
                });
                match section {
                    Section::Created | Section::Saved => self.covers(ui, ctx),
                    Section::All | Section::Week => self.songs(ui, ctx),
                    Section::Follows | Section::Fans => {
                        let mut open = None;
                        for p in &self.content.people {
                            ui.horizontal(|ui| {
                                if cover(ui, &p.avatar, vec2(42., 42.), !self.prefs.offline)
                                    .clicked()
                                    || ui.button(&p.name).clicked()
                                {
                                    open = Some(p.id);
                                }
                            });
                        }
                        if let Some(id) = open {
                            self.go(ctx, Page::Profile(id, Section::Activity));
                        }
                    }
                    Section::Activity => {
                        if let Some(p) = &person {
                            ui.label(&p.bio);
                        }
                        if ui.button("刷新").clicked() {
                            self.load(ctx, false, true);
                        }
                        ui.separator();
                        for a in &self.content.events {
                            if a.missing {
                                ui.small("已删除或不可见");
                            }
                            ui.label(&a.text);
                            ui.horizontal_wrapped(|ui| {
                                for image in &a.images {
                                    cover(ui, image, vec2(96., 96.), !self.prefs.offline);
                                }
                            });
                            ui.separator();
                        }
                    }
                }
            }
            Page::Playlist(p) | Page::Album(p) => {
                let album = matches!(&page, Page::Album(_));
                let details = self
                    .content
                    .collection
                    .clone()
                    .unwrap_or_else(|| p.clone());
                let my_id = self
                    .cache
                    .get(&format!(
                        "{}:{}",
                        self.scope,
                        serde_json::to_string(&Page::Mine).unwrap()
                    ))
                    .and_then(|content| content.person.as_ref())
                    .map(|person| person.id);
                let subscribed = if album {
                    self.cache
                        .get(&format!(
                            "{}:{}",
                            self.scope,
                            serde_json::to_string(&Page::Albums).unwrap()
                        ))
                        .is_some_and(|content| content.covers.iter().any(|item| item.id == p.id))
                        || p.subscribed
                } else {
                    details.subscribed || p.subscribed
                };
                let can_subscribe = album || my_id != Some(details.owner);
                let mut artist_to_open = None;
                let mut creator_to_open = None;
                ui.horizontal_top(|ui| {
                    cover(
                        ui,
                        if details.cover.is_empty() { &p.cover } else { &details.cover },
                        vec2(204., 204.),
                        !self.prefs.offline,
                    );
                    ui.vertical(|ui| {
                        ui.label(if album { "专辑" } else { "歌单" });
                        ui.heading(RichText::new(&details.title).size(32.).strong());
                        if album && !details.artists.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("艺术家：");
                                for artist in &details.artists {
                                    if ui.link(&artist.name).clicked() {
                                        artist_to_open = Some(Collection {
                                            id: artist.id,
                                            title: artist.name.clone(),
                                            ..Default::default()
                                        });
                                    }
                                }
                            });
                        } else if !details.subtitle.is_empty() {
                            if !album && details.owner > 0 {
                                if ui
                                    .small_button(format!("创建者：{}", details.subtitle))
                                    .clicked()
                                {
                                    creator_to_open = Some(details.owner);
                                }
                            } else {
                                ui.label(if album {
                                    format!("艺术家：{}", details.subtitle)
                                } else {
                                    format!("创建者：{}", details.subtitle)
                                });
                            }
                        }
                        if !album && details.privacy == 10 {
                            ui.small("私密歌单");
                        }
                        let count = details
                            .track_count
                            .max(self.content.songs.len() as u64);
                        let duration = self
                            .content
                            .songs
                            .iter()
                            .map(|song| song.seconds)
                            .sum::<f32>();
                        let date = crate::model::date(if album {
                            details.publish_time
                        } else {
                            details.update_time
                        });
                        let release = date.map_or_else(
                            || format!("{count} 首歌曲"),
                            |date| {
                                if album {
                                    format!("{date} · {count} 首歌曲")
                                } else {
                                    format!("更新于 {date} · {count} 首歌曲")
                                }
                            },
                        );
                        if self.content.more {
                            ui.small(release);
                        } else {
                            ui.small(format!("{release} · {}", time(duration)));
                        }
                        if !details.tags.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for tag in &details.tags {
                                    ui.small(format!("#{tag}"));
                                }
                            });
                        }
                        if !album && self.prefs.show_play_counts && details.play_count > 0 {
                            ui.small(format!("{} 次播放", compact_count(details.play_count)));
                        }
                        if !details.description.is_empty() {
                            CollapsingHeader::new("简介").show(ui, |ui| {
                                ui.label(&details.description);
                            });
                        }
                        if can_subscribe {
                            ui.add_enabled_ui(
                                !self.session.is_empty()
                                    && !self.prefs.offline
                                    && !self.change_busy,
                                |ui| {
                                    if ui
                                        .button(if subscribed {
                                            "取消收藏"
                                        } else if album {
                                            "收藏专辑"
                                        } else {
                                            "收藏歌单"
                                        })
                                        .clicked()
                                    {
                                        let id = p.id;
                                        let next = !subscribed;
                                        self.change(ctx, move |api| {
                                            if album {
                                                api.subscribe_album(id, next)?;
                                            } else {
                                                api.subscribe_playlist(id, next)?;
                                            }
                                            Ok(Payload::CollectionSubscription(id, album, next))
                                        });
                                    }
                                },
                            );
                        }
                        if !album && my_id == Some(details.owner) {
                            ui.menu_button("更多", |ui| {
                                if ui.button("编辑信息").clicked() {
                                    self.edit_playlist_id = Some(details.id);
                                    self.edit_playlist_name.clone_from(&details.title);
                                    self.edit_playlist_description.clone_from(&details.description);
                                    self.edit_playlist_tags = details.tags.join(";");
                                    ui.close_menu();
                                }
                                if ui.button("删除歌单").clicked() {
                                    self.delete_playlist_confirm = Some(details.clone());
                                    ui.close_menu();
                                }
                            });
                        }
                    });
                });
                if let Some(artist) = artist_to_open {
                    self.go(ctx, Page::Artist(artist));
                    return;
                }
                if let Some(creator) = creator_to_open {
                    self.go(ctx, Page::Profile(creator, Section::Activity));
                    return;
                }
                ui.add_space(16.);
                self.songs(ui, ctx);
            }
            Page::Artist(p) | Page::ArtistAlbums(p) | Page::ArtistVideos(p) => {
                let main = matches!(&page, Page::Artist(_));
                let details = self.content.collection.clone().unwrap_or_else(|| p.clone());
                ui.horizontal(|ui| {
                    cover(
                        ui,
                        &details.cover,
                        vec2(if main { 160. } else { 100. }, if main { 160. } else { 100. }),
                        !self.prefs.offline,
                    );
                    ui.vertical(|ui| {
                        ui.heading(&details.title);
                        if main && !details.description.is_empty() {
                            ui.label(&details.description);
                        }
                        ui.add_enabled_ui(
                            !self.session.is_empty() && !self.prefs.offline && !self.change_busy,
                            |ui| {
                                if ui.button(if details.subscribed { "取消关注" } else { "关注歌手" }).clicked() {
                                    let id = p.id;
                                    let next = !details.subscribed;
                                    self.change(ctx, move |api| {
                                        api.subscribe_artist(id, next)?;
                                        Ok(Payload::ArtistSubscription(id, next))
                                    });
                                }
                            },
                        );
                    });
                });
                ui.horizontal(|ui| {
                    if ui.button("热门歌曲").clicked() {
                        self.go(ctx, Page::Artist(p.clone()));
                    }
                    if ui.button("专辑").clicked() {
                        self.go(ctx, Page::ArtistAlbums(p.clone()));
                    }
                    if ui.button("MV").clicked() {
                        self.go(ctx, Page::ArtistVideos(p.clone()));
                    }
                });
                if main {
                    self.songs(ui, ctx);
                } else {
                    self.covers(ui, ctx);
                }
            }
            Page::Search(s) | Page::SearchCards(s, _) => {
                ui.heading(format!("搜索「{s}」"));
                let active = if let Page::SearchCards(_, k) = &page {
                    *k
                } else {
                    1
                };
                ui.horizontal(|ui| {
                    for (k, n) in [
                        (1, "歌曲"),
                        (1000, "歌单"),
                        (10, "专辑"),
                        (100, "歌手"),
                        (1004, "MV"),
                    ] {
                        if ui.selectable_label(k == active, n).clicked() {
                            self.go(
                                ctx,
                                if k == 1 {
                                    Page::Search(s.clone())
                                } else {
                                    Page::SearchCards(s.clone(), k)
                                },
                            );
                        }
                    }
                });
                ui.add_space(16.);
                if active == 1 {
                    self.songs(ui, ctx);
                } else {
                    self.covers(ui, ctx);
                }
            }
            Page::Settings => self.settings(ui, ctx),
            other => {
                ui.heading(match other {
                    Page::Search(s) => format!("搜索「{s}」"),
                    Page::Daily => "每日推荐".into(),
                    Page::Fm => "私人 FM".into(),
                    _ => "播放队列".into(),
                });
                self.songs(ui, ctx);
            }
        }
        if self.loading {
            ui.spinner();
        } else if self.content.more && ui.button("加载更多").clicked() {
            self.load(ctx, true, false);
        }
    }
    fn can_save(&self, page: &Page) -> bool {
        if let Page::Profile(id, _) = page {
            self.saved_people
                .get(&self.scope)
                .is_some_and(|v| v.iter().any(|p| p.id == *id))
                || self
                    .cache
                    .get(&format!(
                        "{}:{}",
                        self.scope,
                        serde_json::to_string(&Page::Mine).unwrap()
                    ))
                    .and_then(|c| c.person.as_ref())
                    .is_some_and(|p| p.id == *id)
        } else {
            true
        }
    }
    fn identity_header(&mut self, ctx: &Context, ui: &mut Ui, p: Option<&Person>) {
        let mut go = None;
        ui.horizontal(|ui| {
            ui.menu_button("●", |ui| {
                if ui.button("我").clicked() {
                    go = Some(Page::Mine);
                    ui.close_menu();
                }
                for p in self.saved_people.get(&self.scope).into_iter().flatten() {
                    if ui
                        .button(if p.alias.is_empty() {
                            &p.name
                        } else {
                            &p.alias
                        })
                        .clicked()
                    {
                        go = Some(Page::Profile(p.id, Section::Activity));
                        ui.close_menu();
                    }
                }
                ui.separator();
                if ui.button("管理").clicked() {
                    go = Some(Page::People);
                    ui.close_menu();
                }
            });
            if let Some(p) = p {
                cover(ui, &p.avatar, vec2(52., 52.), !self.prefs.offline);
                ui.heading(&p.name);
            } else {
                ui.heading("我的音乐库");
            }
        });
        if let Some(page) = go {
            self.go(ctx, page);
        }
    }
    fn library_results(&mut self, ui: &mut Ui, ctx: &Context, uid: u64) {
        let query = self.library_query.trim().to_lowercase();
        let mut open = None;
        let mut selected = None;
        let prefix = format!("{}:", self.scope);
        let playlists = &self.content.covers;
        let albums = self
            .cache
            .get(&(prefix.clone() + &serde_json::to_string(&Page::Albums).unwrap()))
            .map(|c| c.covers.as_slice())
            .unwrap_or_default();
        for (label, items, is_album) in [
            ("歌单", playlists.as_slice(), false),
            ("专辑", albums, true),
        ] {
            let mut header = false;
            for p in items
                .iter()
                .filter(|p| p.title.to_lowercase().contains(&query))
            {
                if !header {
                    ui.heading(label);
                    header = true;
                }
                if ui.button(&p.title).clicked() {
                    open = Some(if is_album {
                        Page::Album(p.clone())
                    } else {
                        Page::Playlist(p.clone())
                    });
                }
            }
        }
        let mut results =
            std::collections::BTreeMap::<u64, (Song, std::collections::BTreeSet<String>)>::new();
        let mut covered = std::collections::HashSet::new();
        for (key, c) in &self.cache {
            let Some(route) = key.strip_prefix(&prefix) else {
                continue;
            };
            let Ok(page) = serde_json::from_str::<Page>(route) else {
                continue;
            };
            let (id, label, album) = match page {
                Page::Cloud => (0, "云盘".to_owned(), false),
                Page::Playlist(p)
                    if playlists
                        .iter()
                        .any(|a| a.id == p.id && (a.owner == uid || a.liked)) =>
                {
                    (p.id, p.title, false)
                }
                Page::Album(p) if albums.iter().any(|a| a.id == p.id) => (p.id, p.title, true),
                _ => continue,
            };
            if id != 0 {
                covered.insert((id, album));
            }
            for song in &c.songs {
                if [
                    song.title.as_str(),
                    song.artist.as_str(),
                    song.album.as_str(),
                ]
                .into_iter()
                .any(|s| s.to_lowercase().contains(&query))
                {
                    results
                        .entry(song.id)
                        .or_insert_with(|| (song.clone(), Default::default()))
                        .1
                        .insert(label.clone());
                }
            }
        }
        ui.small(format!("已保存 {} 个歌单或专辑的曲目数据", covered.len()));
        if !results.is_empty() {
            ui.heading("歌曲");
        }
        for (i, (song, sources)) in results.values().enumerate() {
            if ui
                .button(format!("{} · {}", song.title, song.artist))
                .clicked()
            {
                selected = Some(i);
            }
            ui.small(sources.iter().cloned().collect::<Vec<_>>().join(" / "));
        }
        if let Some(i) = selected {
            self.scrobble(ctx, false);
            self.source_id = 0;
            self.queue = results.into_values().map(|(s, _)| s).collect();
            self.play(ctx, i);
        }
        if let Some(page) = open {
            self.go(ctx, page);
        }
    }
    fn manage_people(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.heading("人物管理");
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.identity_id).hint_text("网易云用户 ID"));
            ui.add(TextEdit::singleline(&mut self.alias).hint_text("备注名"));
            if ui.button("添加").clicked() {
                match self.identity_id.trim().parse::<u64>() {
                    Ok(id) if id > 0 => {
                        let list = self.saved_people.entry(self.scope).or_default();
                        if !list.iter().any(|p| p.id == id) {
                            let alias = self.alias.trim();
                            list.push(Person {
                                id,
                                name: id.to_string(),
                                alias: alias.into(),
                                ..Default::default()
                            });
                            self.identity_id.clear();
                            self.alias.clear();
                        }
                    }
                    _ => self.status = "请输入有效的用户 ID".into(),
                }
            }
        });
        let list = self.saved_people.entry(self.scope).or_default();
        let mut action = None;
        let mut open = None;
        let len = list.len();
        for (i, p) in list.iter_mut().enumerate() {
            ui.push_id(p.id, |ui| {
                ui.horizontal(|ui| {
                    ui.label(p.id.to_string());
                    ui.add(TextEdit::singleline(&mut p.alias).hint_text(&p.name));
                    if ui.button("查看").clicked() {
                        open = Some(p.id);
                    }
                    if ui.add_enabled(i > 0, Button::new("上移")).clicked() {
                        action = Some((i, -1));
                    }
                    if ui.add_enabled(i + 1 < len, Button::new("下移")).clicked() {
                        action = Some((i, 1));
                    }
                    if ui.button("移除").clicked() {
                        action = Some((i, 0));
                    }
                });
            });
        }
        if let Some((i, d)) = action {
            if d == 0 {
                list.remove(i);
            } else {
                list.swap(i, (i as isize + d) as usize);
            }
        }
        if let Some(id) = open {
            self.go(ctx, Page::Profile(id, Section::Activity));
        }
    }
    fn poll_manual(&mut self) {
        let Some((scope, job)) = &self.manual else {
            return;
        };
        let scope = *scope;
        let events: Vec<_> = job.rx.try_iter().collect();
        for e in events {
            use crate::manual_cache::Progress;
            match e {
                Progress::Done(r) => {
                    self.manual = None;
                    if scope == self.scope {
                        self.manual_status = r
                            .map(|_| "已更新标记的集合".to_owned())
                            .unwrap_or_else(|e| e);
                    }
                }
                _ if scope != self.scope || self.prefs.offline => {}
                Progress::Status(s) => self.manual_status = s,
                Progress::Collection(t, mut tracks, ids) => {
                    let page = if t.album {
                        Page::Album(t.item)
                    } else {
                        Page::Playlist(t.item)
                    };
                    let key = format!("{scope}:{}", serde_json::to_string(&page).unwrap());
                    if let Some(old) = self.cache.get(&key) {
                        let seen: std::collections::HashSet<_> =
                            tracks.iter().map(|s| s.id).collect();
                        for s in old.songs.iter().filter(|s| !seen.contains(&s.id)) {
                            player::pin(scope, s.id);
                            tracks.push(s.clone());
                        }
                    }
                    let c = Content {
                        songs: tracks,
                        offset: ids.len(),
                        ids,
                        ..Default::default()
                    };
                    if self.page() == page {
                        self.content = c.clone();
                    }
                    self.cache.insert(key, c);
                }
            }
        }
    }
    fn manual_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        use crate::manual_cache::{Job, Target};
        ui.collapsing("按歌单或专辑缓存", |ui| {
            if self.manual.is_some() {
                ui.label(&self.manual_status);
                if ui.button("取消更新").clicked() {
                    if let Some((_, job)) = &self.manual {
                        job.cancel();
                    }
                }
                return;
            }
            let key = |p: &Page| format!("{}:{}", self.scope, serde_json::to_string(p).unwrap());
            let mine = self.cache.get(&key(&Page::Mine));
            let owner = mine.and_then(|c| c.person.as_ref()).map(|p| p.id);
            let mut groups: Vec<(&str, Vec<Collection>, bool)> = vec![];
            for (label, group) in [("我喜欢", 0), ("创建", 1), ("收藏", 2)] {
                groups.push((
                    label,
                    mine.into_iter()
                        .flat_map(|c| &c.covers)
                        .filter(|p| match group {
                            0 => p.liked && Some(p.owner) == owner,
                            1 => !p.liked && Some(p.owner) == owner,
                            _ => Some(p.owner) != owner,
                        })
                        .cloned()
                        .collect(),
                    false,
                ));
            }
            groups.push((
                "专辑",
                self.cache
                    .get(&key(&Page::Albums))
                    .map(|c| c.covers.clone())
                    .unwrap_or_default(),
                true,
            ));
            let mut targets = vec![];
            for (label, items, album) in groups {
                if items.is_empty() {
                    continue;
                }
                ui.collapsing(label, |ui| {
                    ui.horizontal(|ui| {
                        for art in [true, false] {
                            let name = if art { "全部封面" } else { "全部音频" };
                            let mut checked = items.iter().all(|p| {
                                self.marks
                                    .get(&(self.scope, Target::key(album, p.id)))
                                    .is_some_and(|m| if art { m.art } else { m.audio })
                            });
                            if ui.checkbox(&mut checked, name).changed() {
                                for p in &items {
                                    let mark = self
                                        .marks
                                        .entry((self.scope, Target::key(album, p.id)))
                                        .or_default();
                                    if art {
                                        mark.art = checked;
                                    } else {
                                        mark.audio = checked;
                                    }
                                }
                            }
                        }
                    });
                    for p in &items {
                        let mark = self
                            .marks
                            .entry((self.scope, Target::key(album, p.id)))
                            .or_default();
                        ui.horizontal(|ui| {
                            ui.label(&p.title);
                            ui.checkbox(&mut mark.art, "封面");
                            ui.checkbox(&mut mark.audio, "音频");
                        });
                    }
                });
                for item in items {
                    if let Some(mark) = self
                        .marks
                        .get(&(self.scope, Target::key(album, item.id)))
                        .filter(|m| m.art || m.audio)
                    {
                        targets.push(Target {
                            album,
                            item,
                            mark: mark.clone(),
                        });
                    }
                }
            }
            ui.horizontal(|ui| {
                if ui.button("查看我的歌单").clicked() {
                    self.go(ctx, Page::Mine);
                }
                if ui.button("查看收藏专辑").clicked() {
                    self.go(ctx, Page::Albums);
                }
                if ui
                    .add_enabled(
                        !targets.is_empty() && !self.prefs.offline && !self.session.is_empty(),
                        Button::new("更新已标记"),
                    )
                    .clicked()
                {
                    self.manual_status = "准备更新".into();
                    self.manual = Some((
                        self.scope,
                        Job::start(
                            self.api.clone(),
                            self.scope,
                            self.prefs.quality.clone(),
                            targets,
                        ),
                    ));
                }
            });
            if !self.manual_status.is_empty() {
                ui.label(&self.manual_status);
            }
        });
    }
    fn settings(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.heading("设置");
        ui.add_space(16.);
        ui.horizontal(|ui| {
            for (i, title) in ["播放", "缓存", "外观", "其它"].iter().enumerate() {
                ui.selectable_value(&mut self.tab, i, *title);
            }
        });
        ui.separator();
        ui.add_space(12.);
        match self.tab {
            0 => {
                ComboBox::from_label("输出设备")
                    .selected_text(if self.prefs.device.is_empty() {
                        "系统默认"
                    } else {
                        &self.prefs.device
                    })
                    .show_ui(ui, |ui| {
                        let mut selected = self.prefs.device.clone();
                        ui.selectable_value(&mut selected, String::new(), "系统默认");
                        for name in Output::devices() {
                            ui.selectable_value(&mut selected, name.clone(), name);
                        }
                        if selected != self.prefs.device {
                            let result = self
                                .output
                                .as_mut()
                                .map_or(Ok(()), |o| o.switch_device(&selected, self.prefs.volume));
                            match result {
                                Ok(()) => self.prefs.device = selected,
                                Err(e) => self.status = e,
                            }
                        }
                    });
                ui.label("播放音质");
                ui.horizontal_wrapped(|ui| {
                    for (k, n) in [
                        ("standard", "标准"),
                        ("higher", "较高"),
                        ("exhigh", "极高"),
                        ("lossless", "无损"),
                        ("hires", "Hi-Res"),
                    ] {
                        ui.selectable_value(&mut self.prefs.quality, k.into(), n);
                    }
                });
            }
            1 => {
                self.manual_settings(ui, ctx);
                ui.checkbox(&mut self.prefs.cache, "自动保存已播放的完整音频");
                if ui
                    .checkbox(&mut self.prefs.offline, "纪念模式（仅使用本地内容）")
                    .changed()
                {
                    if let Some((_, job)) = &self.manual {
                        job.cancel();
                    }
                    player::cancel_writes();
                    ctx.forget_all_images();
                    self.login_id += 1;
                    self.poll = None;
                    self.qr = None;
                    self.audio_id += 1;
                    self.pending_audio = false;
                    self.load(ctx, false, false);
                }
                if ui
                    .add_enabled(self.manual.is_none(), Button::new("清空封面缓存"))
                    .clicked()
                {
                    match self.artwork.clear() {
                        Ok(()) => {
                            ctx.forget_all_images();
                            self.status = "封面缓存已清空".into();
                        }
                        Err(e) => self.status = e,
                    }
                }
                ComboBox::from_label("音频缓存上限")
                    .selected_text(if self.prefs.cache_mb == 0 {
                        "不限".into()
                    } else {
                        format!("{} MiB", self.prefs.cache_mb)
                    })
                    .show_ui(ui, |ui| {
                        for mb in [512, 1024, 2048, 4096, 8192, 16384, 0] {
                            ui.selectable_value(
                                &mut self.prefs.cache_mb,
                                mb,
                                if mb == 0 {
                                    "不限".into()
                                } else {
                                    format!("{mb} MiB")
                                },
                            );
                        }
                    });
                if ui.button("查看缓存占用").clicked() {
                    let (count, size) = player::usage();
                    self.status = format!("{count} 首完整音频，{:.1} MiB", size as f64 / 1048576.);
                }
                if ui
                    .add_enabled(self.manual.is_none(), Button::new("清空音频缓存"))
                    .clicked()
                {
                    self.status = player::clear()
                        .map(|_| "音频缓存已清空".into())
                        .unwrap_or_else(|e| e);
                }
            }
            2 => {
                ui.checkbox(&mut self.prefs.floating, "悬浮播放器");
                ui.checkbox(&mut self.prefs.show_play_counts, "显示歌单播放次数");
                ui.checkbox(&mut self.prefs.cover_play_button, "显示歌单播放按钮");
                ui.checkbox(&mut self.prefs.song_subtitle, "显示歌单简介");
                ui.add(Slider::new(&mut self.prefs.lyric_size, 18.0..=52.0).text("歌词字号"));
                ui.checkbox(&mut self.prefs.lyrics_background, "歌词页显示专辑封面背景");
                ui.label("外观");
                ui.horizontal(|ui| {
                    for mode in ["自动", "浅色", "深色"] {
                        ui.selectable_value(&mut self.prefs.theme, mode.into(), mode);
                    }
                });
                ComboBox::from_label("主题色")
                    .selected_text(theme_color_name(&self.prefs.theme_color).unwrap_or("默认"))
                    .show_ui(ui, |ui| {
                        for (key, name) in [
                            ("default", "默认"), ("sunset", "日落"), ("ocean", "海洋"),
                            ("forest", "森林"), ("yellow", "黄色"), ("red", "红色"),
                            ("purple", "紫色"), ("navy", "海军蓝"), ("sky", "天空蓝"),
                            ("monochrome", "黑白"), ("orange", "橙色"),
                        ] {
                            ui.selectable_value(&mut self.prefs.theme_color, key.into(), name);
                        }
                    });
            }
            _ => {
                #[cfg(windows)]
                ComboBox::from_label("关闭主窗口时")
                    .selected_text(&self.prefs.close_action)
                    .show_ui(ui, |ui| {
                        for choice in ["询问", "收起到托盘", "退出"] {
                            ui.selectable_value(
                                &mut self.prefs.close_action,
                                choice.into(),
                                choice,
                            );
                        }
                    });
                ui.label("设置云同步");
                ui.add_enabled_ui(
                    !self.session.is_empty()
                        && !self.change_busy
                        && !self.prefs.offline
                        && self.manual.is_none(),
                    |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("导出设置到云盘").clicked() {
                                let people = self
                                    .saved_people
                                    .get(&self.scope)
                                    .into_iter()
                                    .flatten()
                                    .take(500)
                                    .map(|p| crate::backup::Identity {
                                        id: p.id.to_string(),
                                        alias: p.alias.chars().take(100).collect(),
                                        name: p.name.chars().take(100).collect(),
                                    })
                                    .collect();
                                let snapshot =
                                    crate::backup::snapshot(self.prefs.portable(), people);
                                self.status = "正在导出并校验设置…".into();
                                self.change(ctx, move |a| {
                                    a.export_settings(snapshot).map(Payload::Exported)
                                });
                            }
                            if ui.button("从云盘导入设置").clicked() {
                                self.status = "正在读取设置备份…".into();
                                self.change(ctx, |a| a.import_settings().map(Payload::Imported));
                            }
                        });
                    },
                );
                ui.label("自定义网易云音乐 API（留空使用内置服务）");
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [420., 30.],
                        TextEdit::singleline(&mut self.endpoint).hint_text("https://…"),
                    );
                    if ui.button("保存").clicked() {
                        self.switch_account(ctx, self.endpoint.trim().to_owned(), String::new());
                    }
                });
                if self.session.is_empty() {
                    ui.add_space(12.);
                    ui.label("网易云音乐账号登录");
                    ui.horizontal(|ui| {
                        ComboBox::from_label("登录方式")
                            .selected_text(if self.login_phone { "手机号" } else { "邮箱" })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.login_phone, false, "邮箱");
                                ui.selectable_value(&mut self.login_phone, true, "手机号");
                            });
                        if self.login_phone {
                            ui.add_sized(
                                [64., 30.],
                                TextEdit::singleline(&mut self.login_country_code)
                                    .hint_text("国家码"),
                            );
                        }
                        ui.add_sized(
                            [250., 30.],
                            TextEdit::singleline(&mut self.login_identity).hint_text(
                                if self.login_phone { "手机号" } else { "邮箱" },
                            ),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [250., 30.],
                            TextEdit::singleline(&mut self.login_password)
                                .password(true)
                                .hint_text("密码"),
                        );
                        if ui
                            .add_enabled(
                                !self.prefs.offline
                                    && !self.login_identity.trim().is_empty()
                                    && !self.login_password.is_empty(),
                                Button::new("登录"),
                            )
                            .clicked()
                        {
                            let identity = self.login_identity.trim().to_owned();
                            let password = self.login_password.clone();
                            let phone = self.login_phone;
                            let country = self.login_country_code.trim().to_owned();
                            self.login_id += 1;
                            self.poll = None;
                            self.qr = None;
                            self.status = "正在登录…".into();
                            self.task(ctx, Job::Login, self.login_id, move |api| {
                                api.password_login(&identity, &password, phone, &country)
                                    .map(|(code, cookie)| Payload::Login(code, cookie))
                            });
                        }
                    });
                    if ui
                        .add_enabled(!self.prefs.offline, Button::new("获取登录二维码"))
                        .clicked()
                    {
                        self.login_id += 1;
                        self.poll = None;
                        self.qr = None;
                        self.task(ctx, Job::Login, self.login_id, |a| {
                            a.qr().map(|(k, u)| Payload::Qr(k, u))
                        });
                    }
                    if let Some((_, code)) = &self.qr {
                        qr(ui, code);
                        ui.label("使用网易云音乐扫码");
                    }
                } else if ui.button("退出登录").clicked() {
                    self.switch_account(ctx, self.prefs.base.clone(), String::new());
                }
                ui.add_space(16.);
                ui.separator();
                ui.label("Last.fm 听歌同步");
                if !self.lastfm_key.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "已连接{}",
                            if self.prefs.lastfm_name.is_empty() {
                                String::new()
                            } else {
                                format!("：{}", self.prefs.lastfm_name)
                            }
                        ));
                        if ui.button("断开连接").clicked() {
                            #[cfg(windows)]
                            let result = crate::desktop::persist("last.fm", "");
                            #[cfg(not(windows))]
                            let result: std::result::Result<(), String> = Ok(());
                            match result {
                                Ok(()) => {
                                    self.lastfm_key.clear();
                                    self.prefs.lastfm_name.clear();
                                    self.status = "已断开 Last.fm".into();
                                }
                                Err(e) => self.status = format!("无法删除 Last.fm 凭据：{e}"),
                            }
                        }
                    });
                } else {
                    ui.hyperlink_to("打开 Last.fm 授权页面", Api::lastfm_auth_url());
                    ui.label("授权后复制回跳地址中的 token 或完整地址，并粘贴到这里。");
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [330., 30.],
                            TextEdit::singleline(&mut self.lastfm_token).hint_text("Last.fm token"),
                        );
                        if ui
                            .add_enabled(
                                !self.lastfm_token.trim().is_empty() && !self.prefs.offline,
                                Button::new("连接"),
                            )
                            .clicked()
                        {
                            let token = self.lastfm_token.trim().to_owned();
                            self.task(ctx, Job::LastFm, self.scope, move |api| {
                                api.lastfm_session(&token)
                                    .map(|(name, key)| Payload::LastFm(name, key))
                            });
                        }
                    });
                }
                ui.add_space(24.);
                ui.hyperlink_to(
                    "主软件仓库 · qier222/YesPlayMusic",
                    "https://github.com/qier222/YesPlayMusic",
                );
                ui.hyperlink_to(
                    "本构建参考 · 461c/YesPlayMusic",
                    "https://github.com/461c/YesPlayMusic",
                );
            }
        }
    }
    fn position(&self) -> f32 {
        self.output
            .as_ref()
            .and_then(|o| o.sink.as_ref())
            .map_or(0., |s| s.get_pos().as_secs_f32())
    }
    fn player(&mut self, ctx: &Context) {
        let mut pos = self.position();
        let title = self.queue.get(self.index).cloned().unwrap_or_default();
        let playing = self
            .output
            .as_ref()
            .and_then(|o| o.sink.as_ref())
            .is_some_and(|s| !s.is_paused() && !s.empty());
        let w = if self.prefs.floating {
            ctx.screen_rect().width().min(932.) - 32.
        } else {
            ctx.screen_rect().width()
        };
        Area::new("player".into())
            .anchor(
                Align2::CENTER_BOTTOM,
                [0., if self.prefs.floating { -14. } else { 0. }],
            )
            .order(Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(ctx.style().visuals.extreme_bg_color.gamma_multiply(0.96))
                    .corner_radius(if self.prefs.floating { 12 } else { 0 })
                    .inner_margin(Margin::symmetric(16, 8))
                    .stroke(Stroke::new(
                        1_f32,
                        ctx.style().visuals.widgets.noninteractive.bg_stroke.color,
                    ))
                    .show(ui, |ui| {
                        ui.set_width(w - 32.);
                        ui.horizontal(|ui| {
                            if cover(ui, &title.cover, vec2(42., 42.), !self.prefs.offline)
                                .clicked()
                            {
                                if let Some(album) = title.record.clone() {
                                    self.go(ctx, Page::Album(album));
                                } else {
                                    self.show_lyrics = true;
                                }
                            }
                            ui.allocate_ui_with_layout(
                                vec2(w * 0.24, 42.),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.add(
                                        Label::new(RichText::new(&title.title).strong()).truncate(),
                                    );
                                    ui.small(&title.artist);
                                    if !self.pending_audio && !self.status.is_empty() {
                                        ui.add(Label::new(RichText::new(&self.status).size(11.).color(Color32::from_rgb(220, 112, 96))).truncate());
                                    }
                                },
                            );
                            if self.pending_audio {
                                ui.spinner();
                            }
                            if let Some(liked) = self.favorite_ids.as_ref().map(|ids| ids.contains(&title.id)) {
                                if ui.small_button(if liked { "♥" } else { "♡" }).on_hover_text(if liked { "取消喜欢" } else { "喜欢歌曲" }).clicked()
                                    && !self.session.is_empty() && !self.prefs.offline && !self.change_busy {
                                    let id = title.id;
                                    self.change(ctx, move |api| {
                                        api.favorite(id, !liked)?;
                                        Ok(Payload::Changed(Some((id, !liked))))
                                    });
                                }
                            }
                            if matches!(self.page(), Page::Fm)
                                && !self.session.is_empty()
                                && !self.prefs.offline
                                && !self.change_busy
                                && ui.small_button("不喜欢").clicked()
                            {
                                let id = title.id;
                                self.advance(ctx, 1, false);
                                self.change(ctx, move |api| {
                                    api.fm_trash(id)?;
                                    Ok(Payload::Changed(None))
                                });
                            }
                            if icon_button(ui, 2, "上一首", 22., false).clicked() {
                                self.advance(ctx, -1, false);
                            }
                            if icon_button(
                                ui,
                                if playing { 1 } else { 0 },
                                "播放 / 暂停",
                                28.,
                                false,
                            )
                            .clicked()
                            {
                                self.toggle(ctx);
                            }
                            if icon_button(ui, 3, "下一首", 22., false).clicked() {
                                self.advance(ctx, 1, false);
                            }
                            if icon_button(ui, 4, "随机播放", 18., self.prefs.shuffle).clicked()
                            {
                                self.prefs.shuffle = !self.prefs.shuffle;
                            }
                            if icon_button(
                                ui,
                                if self.prefs.repeat == 2 { 6 } else { 5 },
                                ["顺序", "循环", "单曲"][usize::from(self.prefs.repeat.min(2))],
                                18.,
                                self.prefs.repeat > 0,
                            )
                            .clicked()
                            {
                                self.prefs.repeat = (self.prefs.repeat + 1) % 3;
                            }
                            if icon_button(ui, 7, "播放队列", 22., false).clicked() {
                                self.go(ctx, Page::Queue);
                            }
                            if icon_button(ui, 8, "歌词", 22., false).clicked() {
                                self.show_lyrics = true;
                            }
                            if ui
                                .add(
                                    Slider::new(&mut self.prefs.volume, 0.0..=1.0)
                                        .show_value(false),
                                )
                                .changed()
                            {
                                if let Some(s) = self.output.as_ref().and_then(|o| o.sink.as_ref())
                                {
                                    s.set_volume(self.prefs.volume);
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.small(time(pos));
                            ui.spacing_mut().slider_width = w - 138.;
                            if ui
                                .add(
                                    Slider::new(&mut pos, 0.0..=self.duration.max(0.1))
                                        .show_value(false),
                                )
                                .changed()
                            {
                                if let Some(o) = &self.output {
                                    if let Err(e) = o.seek(pos) {
                                        self.status = e;
                                    }
                                }
                            }
                            ui.small(time(self.duration));
                        });
                    });
            });
    }
    fn lyrics_page(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.horizontal(|ui| {
            if ui.button("⌄  收起歌词").clicked() {
                self.show_lyrics = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
            if ui.button("全屏").clicked() {
                let on = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!on));
            }
            let mode = self.prefs.lyric_mode;
            for (key, label) in [(0, "原文"), (1, "译文"), (2, "音译")] {
                ui.selectable_value(&mut self.prefs.lyric_mode, key, label);
            }
            if mode != self.prefs.lyric_mode {
                if let Some(text) = self
                    .queue
                    .get(self.index)
                    .and_then(|s| self.lyric_cache.get(&(self.scope, s.id)))
                {
                    self.lyrics = text.lines(self.prefs.lyric_mode);
                }
            }
        });
        let pos = self.position();
        let current = self
            .lyrics
            .partition_point(|(t, _)| *t <= pos)
            .checked_sub(1);
        ui.columns(2, |cols| {
            if let Some(song) = self.queue.get(self.index).cloned() {
                let w = (cols[0].available_width() * 0.75).min(430.);
                cols[0].vertical_centered(|ui| {
                    ui.add_space(55.);
                    cover(ui, &song.cover, vec2(w, w), !self.prefs.offline);
                    ui.heading(&song.title);
                    ui.label(&song.artist);
                    if ui.button("播放 / 暂停").clicked() {
                        self.toggle(ctx);
                    }
                });
            }
            ScrollArea::vertical()
                .id_salt("lyrics")
                .show(&mut cols[1], |ui| {
                    if self.lyrics.is_empty() {
                        ui.label("暂无歌词");
                    }
                    for (i, (t, line)) in self.lyrics.iter().enumerate() {
                        let active = current == Some(i);
                            let r = ui.add(
                            Label::new(RichText::new(line).size(self.prefs.lyric_size).color(
                                if active {
                                    ui.visuals().strong_text_color()
                                } else {
                                    ui.visuals().weak_text_color()
                                },
                            ))
                            .sense(Sense::click()),
                        );
                        if active {
                            r.scroll_to_me(Some(Align::Center));
                        }
                        if r.clicked() {
                            if let Some(o) = &self.output {
                                let _ = o.seek(*t);
                            }
                        }
                        ui.add_space(10.);
                    }
                });
        });
    }
}
fn compact_count(count: u64) -> String {
    if count >= 10_000 {
        format!("{:.1}万", count as f64 / 10_000.)
    } else {
        count.to_string()
    }
}
fn icon_button(ui: &mut Ui, index: u8, title: &str, size: f32, selected: bool) -> Response {
    let tint = if selected {
        ui.visuals().hyperlink_color
    } else {
        ui.visuals().text_color()
    };
    let u = index as f32 / 13.;
    let image = Image::new(include_image!("../assets/controls.png"))
        .uv(Rect::from_min_max(pos2(u, 0.), pos2(u + 1. / 13., 1.)))
        .fit_to_exact_size(Vec2::splat(size))
        .tint(tint);
    ui.add(ImageButton::new(image).frame(false))
        .on_hover_text(title)
}
fn theme_color_name(theme: &str) -> Option<&'static str> {
    Some(match theme {
        "default" => "默认",
        "sunset" => "日落",
        "ocean" => "海洋",
        "forest" => "森林",
        "yellow" => "黄色",
        "red" => "红色",
        "purple" => "紫色",
        "navy" => "海军蓝",
        "sky" => "天空蓝",
        "monochrome" => "黑白",
        "orange" => "橙色",
        _ => return None,
    })
}
fn theme_accent(theme: &str, dark: bool) -> Color32 {
    let (r, g, b) = match (theme, dark) {
        ("sunset", false) => (221, 36, 118),
        ("sunset", true) => (255, 111, 165),
        ("ocean", false) => (0, 114, 255),
        ("ocean", true) => (90, 162, 255),
        ("forest", false) => (86, 171, 47),
        ("forest", true) => (124, 217, 87),
        ("yellow", false) => (166, 106, 0),
        ("yellow", true) => (255, 215, 94),
        ("red", false) => (215, 45, 62),
        ("red", true) => (255, 115, 129),
        ("purple", false) => (129, 80, 207),
        ("purple", true) => (192, 154, 255),
        ("navy", false) => (24, 58, 131),
        ("navy", true) => (145, 175, 244),
        ("sky", false) => (0, 127, 168),
        ("sky", true) => (108, 219, 255),
        ("monochrome", false) => (37, 37, 37),
        ("monochrome", true) => (237, 237, 237),
        ("orange", false) => (196, 81, 11),
        ("orange", true) => (255, 174, 112),
        _ => (51, 94, 234),
    };
    Color32::from_rgb(r, g, b)
}
fn titlebar(ctx: &Context, title: &str) {
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    TopBottomPanel::top("window-title")
        .exact_height(32.)
        .frame(Frame::new().fill(if ctx.style().visuals.dark_mode {
            Color32::BLACK
        } else {
            Color32::WHITE
        }))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (r, resp) = ui.allocate_exact_size(
                    vec2((ui.available_width() - 150.).max(32.), 32.),
                    Sense::click_and_drag(),
                );
                ui.painter().text(
                    r.left_center() + vec2(12., 0.),
                    Align2::LEFT_CENTER,
                    title,
                    FontId::proportional(12.),
                    ui.visuals().text_color(),
                );
                if resp.double_clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
                } else if resp.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                for (label, cmd) in [
                    ("─", ViewportCommand::Minimized(true)),
                    (
                        if max { "❐" } else { "□" },
                        ViewportCommand::Maximized(!max),
                    ),
                    ("×", ViewportCommand::Close),
                ] {
                    if ui
                        .add_sized([41., 30.], Button::new(label).frame(false))
                        .clicked()
                    {
                        ctx.send_viewport_cmd(cmd);
                    }
                }
            });
        });
}
fn cover(ui: &mut Ui, url: &str, size: Vec2, network: bool) -> Response {
    if let Some(uri) = artwork_uri(ui.ctx(), url, network) {
        ui.add(
            Image::new(uri)
                .fit_to_exact_size(size)
                .corner_radius(8)
                .sense(Sense::click()),
        )
    } else {
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        ui.painter().rect_filled(r, 8., ui.visuals().faint_bg_color);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            "♫",
            FontId::proportional(size.y * 0.35),
            ui.visuals().weak_text_color(),
        );
        resp
    }
}
fn artwork_uri(ctx: &Context, url: &str, network: bool) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    let scope = ctx.data(|d| {
        d.get_temp::<Option<u64>>(Id::new("artwork-scope"))
            .flatten()
    });
    if !network && scope.is_none() {
        return None;
    }
    let secure = url.replacen("http://", "https://", 1);
    Some(scope.map_or(secure.clone(), |scope| {
        format!(
            "kkart://{scope}/{}/{secure}",
            if network { "online" } else { "offline" }
        )
    }))
}
fn feature(
    ui: &mut Ui,
    w: f32,
    label: &str,
    color: Color32,
    image: Option<&str>,
    network: bool,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 198.), Sense::click());
    ui.painter().rect_filled(r, 16., color);
    if let Some(uri) = image.and_then(|url| artwork_uri(ui.ctx(), url, network)) {
        Image::new(uri)
            .corner_radius(16)
            .paint_at(ui, r);
    }
    ui.painter().text(
        r.left_center() + vec2(25., 0.),
        Align2::LEFT_CENTER,
        if label == "每日推荐" {
            "每日\n推荐"
        } else {
            label
        },
        FontId::proportional(if label == "每日推荐" { 56. } else { 38. }),
        Color32::WHITE,
    );
    resp.clicked()
}
fn qr(ui: &mut Ui, code: &qrcode::QrCode) {
    let n = code.width();
    let cell = 4.;
    let side = (n + 8) as f32 * cell;
    let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    ui.painter().rect_filled(r, 0., Color32::WHITE);
    for y in 0..n {
        for x in 0..n {
            if code[(x, y)] == qrcode::Color::Dark {
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        r.min + vec2((x + 4) as f32 * cell, (y + 4) as f32 * cell),
                        Vec2::splat(cell),
                    ),
                    0.,
                    Color32::BLACK,
                );
            }
        }
    }
}
impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, &format!("queue-{}", self.scope), &self.queue);
        eframe::set_value(storage, &format!("index-{}", self.scope), &self.index);
        eframe::set_value(storage, "multilingual-lyrics", &self.lyric_cache);
        eframe::set_value(storage, "manual-marks", &self.marks);
        eframe::set_value(storage, "people", &self.saved_people);
        eframe::set_value(storage, "preferences", &self.prefs);
        eframe::set_value(storage, "snapshots", &self.cache);
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        #[cfg(windows)]
        {
            use crate::desktop::Action::*;
            let mut actions = Vec::new();
            while let Some(a) = self.desktop.as_ref().and_then(|d| d.next()) {
                actions.push(a);
            }
            if !ctx.wants_keyboard_input() {
                for (key, action) in [
                    (Key::P, Play),
                    (Key::ArrowLeft, Previous),
                    (Key::ArrowRight, Next),
                    (Key::ArrowUp, Louder),
                    (Key::ArrowDown, Quieter),
                    (Key::L, Like),
                    (Key::M, Minimize),
                ] {
                    if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, key)) {
                        actions.push(action);
                    }
                }
            }
            for a in actions {
                match a {
                    Play => self.toggle(ctx),
                    Previous => self.advance(ctx, -1, false),
                    Next => self.advance(ctx, 1, false),
                    Restore => {
                        self.hidden = false;
                        crate::desktop::restore(ctx);
                    }
                    Repeat => self.prefs.repeat = (self.prefs.repeat + 1) % 3,
                    Like => {
                        if let (Some(song), Some(ids)) =
                            (self.queue.get(self.index), &self.favorite_ids)
                        {
                            let id = song.id;
                            let like = !ids.contains(&id);
                            self.change(ctx, move |api| {
                                api.favorite(id, like)?;
                                Ok(Payload::Changed(Some((id, like))))
                            });
                        }
                    }
                    Quit => {
                        self.quitting = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    Minimize => {
                        if self.hidden || ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
                            self.hidden = false;
                            crate::desktop::restore(ctx);
                        } else {
                            if self.desktop.is_some() {
                                self.hidden = true;
                                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                            } else {
                                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                            }
                        }
                    }
                    Louder | Quieter => {
                        self.prefs.volume = (self.prefs.volume
                            + if matches!(a, Louder) { 0.1 } else { -0.1 })
                        .clamp(0., 1.);
                        if let Some(s) = self.output.as_ref().and_then(|o| o.sink.as_ref()) {
                            s.set_volume(self.prefs.volume);
                        }
                    }
                }
            }
        }
        #[cfg(windows)]
        {
            if ctx.input(|i| i.viewport().close_requested())
                && !self.quitting
                && self.desktop.is_some()
            {
                match self.prefs.close_action.as_str() {
                    "退出" => {}
                    "收起到托盘" => {
                        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                        self.hidden = true;
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                    }
                    _ => {
                        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                        self.close_dialog = true;
                    }
                }
            }
            if self.close_dialog {
                Window::new("关闭主窗口")
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("收起到托盘").clicked() {
                                self.close_dialog = false;
                                self.hidden = true;
                                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                            }
                            if ui.button("退出").clicked() {
                                self.close_dialog = false;
                                self.quitting = true;
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                            if ui.button("取消").clicked() {
                                self.close_dialog = false;
                            }
                        });
                    });
            }
        }
        ctx.set_theme(match self.prefs.theme.as_str() {
            "浅色" => ThemePreference::Light,
            "深色" => ThemePreference::Dark,
            _ => ThemePreference::System,
        });
        ctx.style_mut(|style| {
            let accent = theme_accent(&self.prefs.theme_color, style.visuals.dark_mode);
            style.visuals.selection.bg_fill = accent.gamma_multiply(0.28);
            style.visuals.widgets.active.bg_fill = accent;
            style.visuals.widgets.hovered.bg_fill = accent.gamma_multiply(0.24);
            style.visuals.hyperlink_color = accent;
            style.visuals.panel_fill = if style.visuals.dark_mode {
                Color32::from_rgb(12, 12, 13)
            } else {
                Color32::from_rgb(250, 250, 251)
            };
        });
        if self.startup {
            self.startup = false;
            self.load(ctx, false, false);
        }
        self.events(ctx);
        self.poll_manual();
        self.upload_dropped_files(ctx);
        #[cfg(windows)]
        if let Some(d) = &mut self.desktop {
            let song = self.queue.get(self.index);
            let liked = song
                .and_then(|s| self.favorite_ids.as_ref().map(|ids| ids.contains(&s.id)))
                .filter(|_| !self.prefs.offline && !self.change_busy && !self.session.is_empty());
            let playing = self
                .output
                .as_ref()
                .and_then(|o| o.sink.as_ref())
                .is_some_and(|s| !s.is_paused() && !s.empty());
            d.update_track(
                song.map_or("YesPlayMusic", |s| s.title.as_str()),
                playing,
                liked,
            );
        }
        let page = self.page();
        let eligible = match &page {
            Page::Mine | Page::Albums | Page::FollowedArtists | Page::Cloud => true,
            Page::Profile(..) => self.can_save(&page),
            Page::Playlist(p) | Page::Album(p) => {
                let parent = if matches!(page, Page::Album(_)) {
                    Page::Albums
                } else {
                    Page::Mine
                };
                self.cache
                    .get(&format!(
                        "{}:{}",
                        self.scope,
                        serde_json::to_string(&parent).unwrap()
                    ))
                    .is_some_and(|c| c.covers.iter().any(|a| a.id == p.id))
            }
            _ => false,
        };
        let artwork_available = !self.prefs.offline || eligible || self.show_lyrics;
        ctx.data_mut(|d| {
            d.insert_temp(
                Id::new("artwork-scope"),
                artwork_available.then_some(self.scope),
            )
        });
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
            self.go(ctx, Page::Explore("全部".into()));
            self.focus_search = true;
        }
        if !ctx.wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space))
        {
            self.toggle(ctx);
        }
        if self.show_lyrics && ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            self.show_lyrics = false;
        }
        if cfg!(windows) {
            titlebar(
                ctx,
                self.queue
                    .get(self.index)
                    .map(|s| s.title.as_str())
                    .unwrap_or("YesPlayMusic"),
            );
        }
        let lyric_background = if self.show_lyrics && self.prefs.lyrics_background {
            self.queue
                .get(self.index)
                .and_then(|song| artwork_uri(ctx, &song.cover, !self.prefs.offline))
        } else {
            None
        };
        if let Some(uri) = &lyric_background {
            let rect = ctx.screen_rect();
            Area::new("lyrics-background".into())
                .order(Order::Background)
                .fixed_pos(rect.min)
                .show(ctx, |ui| {
                    let (area, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                    ui.put(
                        area,
                        Image::new(uri.clone())
                            .fit_to_exact_size(rect.size())
                            .tint(Color32::from_rgba_unmultiplied(255, 255, 255, 110)),
                    );
                    ui.painter().rect_filled(
                        area,
                        0.,
                        if ui.visuals().dark_mode {
                            Color32::from_rgba_unmultiplied(12, 12, 13, 180)
                        } else {
                            Color32::from_rgba_unmultiplied(250, 250, 251, 180)
                        },
                    );
                });
        }
        if !self.show_lyrics {
            self.nav(ctx);
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(if lyric_background.is_some() {
                        Color32::TRANSPARENT
                    } else {
                        ctx.style().visuals.panel_fill
                    })
                    .inner_margin(Margin::symmetric((ctx.screen_rect().width() * 0.1).clamp(44., 144.) as i8, 20)),
            )
            .show(ctx, |ui| {
                if let Page::Video(_, title) = self.page() {
                    ui.heading(title);
                    let w = ui.available_width();
                    let h = (w * 9. / 16.).min((ui.available_height() - 64.).max(1.));
                    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                    ui.painter().rect_filled(rect, 0., Color32::BLACK);
                    #[cfg(windows)]
                    if let Some(v) = &mut self.video {
                        if let Err(e) = v.draw(ui, rect) {
                            self.status = e.to_string();
                        }
                    }
                    if self.loading {
                        ui.spinner();
                    }
                    if self.prefs.offline {
                        ui.label("纪念模式已暂停在线视频");
                    } else if !self.status.is_empty() {
                        ui.label(&self.status);
                        if ui.button("重试").clicked() {
                            self.load(ctx, false, true);
                        }
                    }
                } else if self.show_lyrics {
                    self.lyrics_page(ui, ctx);
                } else {
                    ScrollArea::vertical().id_salt(self.key()).show(ui, |ui| {
                        self.body(ui, ctx);
                        if !self.status.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&self.status);
                                if ui.button("重试").clicked() {
                                    self.load(ctx, false, true);
                                }
                            });
                        }
                        ui.add_space(110.);
                    });
                }
            });
        if let Some(collection) = self.delete_playlist_confirm.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            Window::new("删除歌单")
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(format!("确定删除「{}」吗？此操作无法撤销。", collection.title));
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() {
                            cancel = true;
                        }
                        ui.add_enabled_ui(
                            !self.change_busy && !self.prefs.offline && !self.session.is_empty(),
                            |ui| {
                                if ui.button("删除").clicked() {
                                    confirm = true;
                                }
                            },
                        );
                    });
                });
            if !open || cancel {
                self.delete_playlist_confirm = None;
            } else if confirm {
                self.delete_playlist_confirm = None;
                let id = collection.id;
                self.change(ctx, move |api| {
                    api.delete_playlist(id)?;
                    Ok(Payload::PlaylistDeleted(id))
                });
            }
        }
        if let Some(id) = self.edit_playlist_id {
            let mut open = true;
            let mut save = false;
            let mut cancel = false;
            Window::new("编辑歌单信息")
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .collapsible(false)
                .resizable(true)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label("歌单名称");
                    ui.add(TextEdit::singleline(&mut self.edit_playlist_name).desired_width(360.));
                    ui.label("简介");
                    ui.add(
                        TextEdit::multiline(&mut self.edit_playlist_description)
                            .desired_width(360.)
                            .desired_rows(5),
                    );
                    ui.label("标签（用分号分隔）");
                    ui.add(TextEdit::singleline(&mut self.edit_playlist_tags).desired_width(360.));
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() {
                            cancel = true;
                        }
                        ui.add_enabled_ui(
                            !self.change_busy
                                && !self.prefs.offline
                                && !self.session.is_empty()
                                && !self.edit_playlist_name.trim().is_empty(),
                            |ui| {
                                if ui.button("保存").clicked() {
                                    save = true;
                                }
                            },
                        );
                    });
                });
            if !open || cancel {
                self.edit_playlist_id = None;
            } else if save {
                self.edit_playlist_id = None;
                let name = self.edit_playlist_name.trim().to_owned();
                let description = self.edit_playlist_description.trim().to_owned();
                let tags = self
                    .edit_playlist_tags
                    .split(';')
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                self.change(ctx, move |api| {
                    api.update_playlist(id, &name, &description, &tags.join(";"))?;
                    Ok(Payload::PlaylistUpdated(id, name, description, tags))
                });
            }
        }
        if !self.show_lyrics && !matches!(self.page(), Page::Video(..)) {
            self.player(ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(
            if self.output.is_some() || self.poll.is_some() {
                150
            } else {
                800
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn theme_palette_is_persisted_and_uses_light_or_dark_accents() {
        let mut prefs = Preferences::default();
        prefs.theme_color = "forest".into();
        prefs.lyrics_background = false;
        prefs.cover_play_button = false;
        prefs.show_play_counts = false;
        prefs.song_subtitle = true;
        let portable = prefs.portable();
        let mut restored = Preferences::default();
        restored.import_portable(&portable);
        assert_eq!(restored.theme_color, "forest");
        assert!(!restored.lyrics_background);
        assert!(!restored.cover_play_button);
        assert!(!restored.show_play_counts);
        assert!(restored.song_subtitle);
        assert_eq!(theme_accent("sunset", false), Color32::from_rgb(221, 36, 118));
        assert_eq!(theme_accent("sunset", true), Color32::from_rgb(255, 111, 165));
    }
    #[test]
    fn offline_routes_render_and_temporary_people_are_isolated() {
        let ctx = Context::default();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        app.prefs.offline = true;
        let mut frame = eframe::Frame::_new_kittest();
        let person_page = Page::Profile(42, Section::Activity);
        assert!(!app.can_save(&person_page));
        app.saved_people.entry(app.scope).or_default().push(Person {
            id: 42,
            ..Default::default()
        });
        assert!(app.can_save(&person_page));
        let artist = Collection {
            id: 17,
            title: "歌手".into(),
            cover: String::new(),
            ..Default::default()
        };
        for page in [
            Page::Explore("全部".into()),
            Page::NewAlbums,
            Page::LikedSongs,
            Page::Cloud,
            Page::Mine,
            Page::Albums,
            Page::FollowedArtists,
            Page::Settings,
            Page::Queue,
            Page::People,
            Page::Artist(artist.clone()),
            Page::ArtistAlbums(artist.clone()),
            Page::ArtistVideos(artist),
            person_page,
        ] {
            app.go(&ctx, page);
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 840.))),
                    ..Default::default()
                },
                |ctx| eframe::App::update(&mut app, ctx, &mut frame),
            );
            assert!(!output.shapes.is_empty());
            assert!(!app.loading);
        }
    }
}
