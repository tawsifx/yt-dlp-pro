# App replay

Build: `/Users/tawsifx/yt-dlp-rs/rust/app/target/release/yt-dlp-rs`

Passed: 45/47

Fallback rate: not reported by this build

## Distinct differences

| Cases | Id | Where | Kind |
| ---: | --- | --- | --- |
| 2 | `49c088c6` | `stdout` | lines missing |

## Failing cases

### extractor-descriptions

Arguments: `--no-config --extractor-descriptions`

at stdout (lines missing), line 13, length 32142 expected, 30984 got

stdout:

```diff
  ⋮
  24tv.ua
  3qsdn: 3Q SDN
  3sat
- 4tube
  56.com
  7plus
  9c9media
  ⋮
  Allocine
  Allstar
  AllstarProfile
- AlphaPorno
  altcensored
  altcensored:channel
  Alura: [alura]
  ⋮
  BBVTVRecordings: [bbvtv]
  BeaconTv
  Beatport
- Beeg
  BerufeTV
  Bet
  bfmtv
  ⋮
  blogger.com
  Bloomberg
  Bluesky
- BongaCams
  Boosty
  BostonGlobe
  Box
  ⋮
  BusinessInsider
  BuzzFeed
  Caltrans
- CAM4
  CamFMEpisode
  CamFMShow
- CamModels
- Camsoda
  CamtasiaEmbed
  Canal1
  CanalAlpha
  ⋮
  CeskaTelevize
  CGTN
  CharlieRose
- Chaturbate
  Chilloutzone
  chzzk:live
  chzzk:video
  ⋮
  Dropout: [dropout]
  DropoutSeason
  DrTalks
- DrTuber
  drtv
  drtv:live
  drtv:season
  ⋮
  ElPais: El País
  ElTreceTV: El Trece TV (Argentina)
  Embedly
- EMPFlix
  Epicon
  EpiconSeries
  EpidemicSound
  eplus: [eplus] e+ (イープラス)
  Epoch
- Eporner
- Erocast
- EroProfile: [eroprofile]
- EroProfile:album
  ERRArhiiv
  ERRJupiter
  ertflix: ERTFLIX videos
  ⋮
  Faulio
  FaulioLive
  faz.net
- fc2: [fc2]
- fc2:embed
- fc2:live
  Fczenit
  Fifa
  FilmArchiv: FILMARCHIV ON
  ⋮
  FrontendMastersLesson: [frontendmasters]
  Funk
  Funker530
- Fux
  FuyinTV
  Gab
  Gaia: [gaia]
  ⋮
  hbo
  HearThisAt
  Heise
- HellPorno
  hetklokhuis
  hgtv.com:show
  HGTVDe
  ⋮
  ivi:compilation: ivi.ru compilations
  ivideon: Ivideon TV
  Ivoox
- iwara: [iwara]
- iwara:playlist: [iwara]
- iwara:user: [iwara]
  Ixigua
  Jamendo
  JamendoAlbum
  ⋮
  LocipoPlaylist
  Loco
  loom
- LoveHomePorn
  LRTRadio
  LRTStream
  LRTVOD
  ⋮
  mangomolo:live
  mangomolo:video
  MangoTV: 芒果TV
- ManyVids
  MaoriTV
  massengeschmack.tv
  Masters
  ⋮
  Mojevideo: mojevideo.sk
  Monstercat
  monstersiren: 塞壬唱片
- MovieFap
  moviepilot: Moviepilot trailer
  MovingImage
  MSN
  mtg: MTG services
  mtv
  MujRozhlas
- Murrtube
  MuseAI
  MuseScore
  Mux
  ⋮
  MySpace:album
  MySpass
  MyVideoGe
- MyVidster
  Mzaalo
  n-tv.de
  N1Info:article
  ⋮
  njoy:embed
  NobelPrize
  NoicePodcast
- NonkTube
- NoodleMagazine
  NOSNLArticle
  Nova: TN.cz, Prásk.tv, Nova.cz, Novaplus.cz, FANDA.tv, Krásná.cz and Doma.cz
  NovaEmbed
  ⋮
  NRKTVSeries
  nts.live
  ntv.ru
- NubilesPorn: [nubiles-porn]
- Nuvid
  NYTimes
  NYTimesArticle
  NYTimesCookingGuide
  ⋮
  pbs: Public Broadcasting Service (PBS) and member stations: PBS: Public Broadcasting Service, APT - Alabama Public Television (WBIQ), GPB/Georgia Public Broadcasting (WGTV), Mississippi Public Broadcasting (WMPN), Nashville Public Television (WNPT), WFSU-TV (WFSU), WSRE (WSRE), WTCI (WTCI), WPBA/Channel 30 (WPBA), Alaska Public Media (KAKM), Arizona PBS (KAET), KNME-TV/Channel 5 (KNME), Vegas PBS (KLVX), AETN/ARKANSAS ETV NETWORK (KETS), KET (WKLE), WKNO/Channel 10 (WKNO), LPB/LOUISIANA PUBLIC BROADCASTING (WLPB), OETA (KETA), Ozarks Public Television (KOZK), WSIU Public Broadcasting (WSIU), KEET TV (KEET), KIXE/Channel 9 (KIXE), KPBS San Diego (KPBS), KQED (KQED), KVIE Public Television (KVIE), PBS SoCal/KOCE (KOCE), ValleyPBS (KVPT), CONNECTICUT PUBLIC TELEVISION (WEDH), KNPB Channel 5 (KNPB), SOPTV (KSYS), Rocky Mountain PBS (KRMA), KENW-TV3 (KENW), KUED Channel 7 (KUED), Wyoming PBS (KCWC), Colorado Public Television / KBDI 12 (KBDI), KBYU-TV (KBYU), Thirteen/WNET New York (WNET), WGBH/Channel 2 (WGBH), WGBY (WGBY), NJTV Public Media NJ (WNJT), WLIW21 (WLIW), mpt/Maryland Public Television (WMPB), WETA Television and Radio (WETA), WHYY (WHYY), PBS 39 (WLVT), WVPT - Your Source for PBS and More! (WVPT), Howard University Television (WHUT), WEDU PBS (WEDU), WGCU Public Media (WGCU), WPBT2 (WPBT), WUCF TV (WUCF), WUFT/Channel 5 (WUFT), WXEL/Channel 42 (WXEL), WLRN/Channel 17 (WLRN), WUSF Public Broadcasting (WUSF), ETV (WRLK), UNC-TV (WUNC), PBS Hawaii - Oceanic Cable Channel 10 (KHET), Idaho Public Television (KAID), KSPS (KSPS), OPB (KOPB), KWSU/Channel 10 & KTNW/Channel 31 (KWSU), WILL-TV (WILL), Network Knowledge - WSEC/Springfield (WSEC), WTTW11 (WTTW), Iowa Public Television/IPTV (KDIN), Nine Network (KETC), PBS39 Fort Wayne (WFWA), WFYI Indianapolis (WFYI), Milwaukee Public Television (WMVS), WNIN (WNIN), WNIT Public Television (WNIT), WPT (WPNE), WVUT/Channel 22 (WVUT), WEIU/Channel 51 (WEIU), WQPT-TV (WQPT), WYCC PBS Chicago (WYCC), WIPB-TV (WIPB), WTIU (WTIU), CET  (WCET), ThinkTVNetwork (WPTD), WBGU-TV (WBGU), WGVU TV (WGVU), NET1 (KUON), Pioneer Public Television (KWCM), SDPB Television (KUSD), TPT (KTCA), KSMQ (KSMQ), KPTS/Channel 8 (KPTS), KTWU/Channel 11 (KTWU), East Tennessee PBS (WSJK), WCTE-TV (WCTE), WLJT, Channel 11 (WLJT), WOSU TV (WOSU), WOUB/WOUC (WOUB), WVPB (WVPB), WKYU-PBS (WKYU), KERA 13 (KERA), MPBN (WCBB), Mountain Lake PBS (WCFE), NHPTV (WENH), Vermont PBS (WETK), witf (WITF), WQED Multimedia (WQED), WMHT Educational Telecommunications (WMHT), Q-TV (WDCQ), WTVS Detroit Public TV (WTVS), CMU Public Television (WCMU), WKAR-TV (WKAR), WNMU-TV Public TV 13 (WNMU), WDSE - WRPT (WDSE), WGTE TV (WGTE), Lakeland Public Television (KAWE), KMOS-TV - Channels 6.1, 6.2 and 6.3 (KMOS), MontanaPBS (KUSM), KRWG/Channel 22 (KRWG), KACV (KACV), KCOS/Channel 13 (KCOS), WCNY/Channel 24 (WCNY), WNED (WNED), WPBS (WPBS), WSKG Public TV (WSKG), WXXI (WXXI), WPSU (WPSU), WVIA Public Media Studios (WVIA), WTVI (WTVI), Western Reserve PBS (WNEO), WVIZ/PBS ideastream (WVIZ), KCTS 9 (KCTS), Basin PBS (KPBT), KUHT / Channel 8 (KUHT), KLRN (KLRN), KLRU (KLRU), WTJX Channel 12 (WTJX), WCVE PBS (WCVE), KBTC Public Television (KBTC)
  PBSKids
  PearVideo
- PeekVids
  peer.tv
  PeerTube
  PeerTube:Playlist
  ⋮
  player.sky.it
  PlayerFm
  PlaySuisse: [playsuisse]
- PlayVids
  pluralsight: [pluralsight]
  pluralsight:course
  PlyrEmbed
  ⋮
  polskieradio:podcast:list
  Popcorntimes
  PopcornTV
- Pornbox
- PornerBros
- PornFlip
- PornHub: [pornhub] PornHub and Thumbzilla
- PornHubPagedVideoList: [pornhub]
- PornHubPlaylist: [pornhub]
- PornHubUser: [pornhub]
- PornHubUserVideosUpload: [pornhub]
- Pornotube
- PornTop
- PornTube
- Pr0gramm
  PrankCast
  PrankCastPost
  PremiershipRugby
  ⋮
  RedBullTV
  RedBullTVRrnContent
  Reddit
- RedGifs
- RedGifsSearch: Redgifs search
- RedGifsUser: Redgifs user
- RedTube
  ReverbNation
  RideHome
  RinseFM
  ⋮
  rtvslo.si
  rtvslo.si:show
  RudoVideo
- Rule34Video
  Rumble
  RumbleChannel
  RumbleEmbed
  ⋮
  ScreenRec
  ScrippsNetworks
  scrippsnetworks:watch
- Scrolller
  Sen
  senate.gov
  senate.gov:isvp
  ⋮
  SkyNewsAU
  Slideshare
  SlidesLive
- Slutload
  smotrim
  smotrim:audio
  smotrim:live
  ⋮
  southparkstudios.nu
  SovietsCloset
  SovietsClosetPlaylist
- SpankBang
- SpankBangPlaylist
  Spiegel
  Sport5
  sporteurope
  ⋮
  Streamable
  StreamCZ
  StreetVoice
- Stripchat
  stv:player
  stvr: Slovak Television and Radio (formerly RTVS)
  Subsplash
  subsplash:playlist
  Substack
- SunPorno
  sverigesradio:episode
  sverigesradio:publication
  svt:page
  ⋮
  TheWeatherChannel
  ThisAmericanLife
  ThisOldHouse: [thisoldhouse]
- ThisVid
- ThisVidMember
- ThisVidPlaylist
  ThreeSpeak
  ThreeSpeakUser
  TikTok
  ⋮
  tiktok:user
  TLC
  TMZ
- TNAFlix
- TNAFlixNetworkEmbed
  toggle
  toggo
  tokfm:audition
  ⋮
  twitter:event
  twitter:shortener
  twitter:spaces
- Txxx
  udemy: [udemy]
  udemy:course: [udemy]
  UDNEmbed: 聯合影音
  ⋮
  wykop:post
  wykop:post:comment
  XboxClips
- XHamster
- XHamsterEmbed
- XHamsterUser
  XiaoHongShu: 小红书
  ximalaya: 喜马拉雅FM
  ximalaya:album: 喜马拉雅FM 专辑
  Xinpianchang: 新片场
- XNXX
- XVideos
- xvideos:quickies
- XXXYMovies
  yahoo
  yahoo:japannews: Yahoo! Japan News
  yahoo:search: "yvsearch:" prefix (e.g. "yvsearch:running tortoise")
  ⋮
  YappyProfile
  yfanefa
  YleAreena
- YouJizz
  youku: 优酷
  youku:show
  YouNowChannel
  YouNowLive
  YouNowMoment
- YouPorn
- YouPornCategory: YouPorn category, with sorting, filtering and pagination
- YouPornChannel: YouPorn channel, with sorting and pagination
- YouPornCollection: YouPorn collection (user playlist), with sorting and pagination
- YouPornStar: YouPorn Pornstar, with description, sorting and pagination
- YouPornTag: YouPorn tag (porntags), with sorting, filtering and pagination
- YouPornVideos: YouPorn video (browse) playlists, with sorting, filtering and pagination
  youtube: [youtube] YouTube
  youtube:clip: [youtube]
  youtube:favorites: [youtube] YouTube liked videos; ":ytfav" keyword (requires cookies)
  ⋮
  ZattooRecordings: [zattoo]
  zdf
  zdf:channel
- ZenPorn
  ZetlandDKArticle
  Zhihu
  zingmp3: zingmp3.vn
  ⋮
```

### list-extractors

Arguments: `--no-config --list-extractors`

at stdout (lines missing), line 15, length 23460 expected, 22402 got

stdout:

```diff
  ⋮
  24tv.ua
  3qsdn
  3sat
- 4tube
  56.com
  7plus
  9c9media
  ⋮
  Allocine
  Allstar
  AllstarProfile
- AlphaPorno
  altcensored
  altcensored:channel
  Alura
  ⋮
  BBVTVRecordings
  BeaconTv
  Beatport
- Beeg
- BehindKink (CURRENTLY BROKEN)
  BerufeTV
  Bet
  bfi:player (CURRENTLY BROKEN)
  ⋮
  blogger.com
  Bloomberg
  Bluesky
- BongaCams
  Boosty
  BostonGlobe
  Box
  ⋮
  BuzzFeed
  BYUtv (CURRENTLY BROKEN)
  Caltrans
- CAM4
  CamFMEpisode
  CamFMShow
- CamModels
- Camsoda
  CamtasiaEmbed
  Canal1
  CanalAlpha
  ⋮
  CeskaTelevize
  CGTN
  CharlieRose
- Chaturbate
  Chilloutzone
  chzzk:live
  chzzk:video
  ⋮
  Dropout
  DropoutSeason
  DrTalks
- DrTuber
  drtv
  drtv:live
  drtv:season
  ⋮
  ElPais
  ElTreceTV
  Embedly
- EMPFlix
  Epicon
  EpiconSeries
  EpidemicSound
  eplus
  Epoch
- Eporner
- Erocast
- EroProfile
- EroProfile:album
  ERRArhiiv
  ERRJupiter
  ertflix
  ⋮
  Faulio
  FaulioLive
  faz.net
- fc2
- fc2:embed
- fc2:live
  Fczenit
  Fifa
  FilmArchiv
  ⋮
  FrontendMastersLesson
  Funk
  Funker530
- Fux
  FuyinTV
  Gab
  Gaia
  ⋮
  hbo
  HearThisAt
  Heise
- HellPorno
  hetklokhuis
  hgtv.com:show
  HGTVDe
  ⋮
  ivi:compilation
  ivideon
  Ivoox
- iwara
- iwara:playlist
- iwara:user
  Ixigua
  Jamendo
  JamendoAlbum
  ⋮
  Loco
  loom
  loom:folder (CURRENTLY BROKEN)
- LoveHomePorn
  LRTRadio
  LRTStream
  LRTVOD
  ⋮
  mangomolo:live
  mangomolo:video
  MangoTV
- ManyVids
  MaoriTV
  Markiza (CURRENTLY BROKEN)
  MarkizaPage (CURRENTLY BROKEN)
  ⋮
  Monstercat
  monstersiren
  Motorsport (CURRENTLY BROKEN)
- MovieFap
  moviepilot
  MovingImage
  MSN
  ⋮
  MTVUutisetArticle (CURRENTLY BROKEN)
  MuenchenTV (CURRENTLY BROKEN)
  MujRozhlas
- Murrtube
- MurrtubeUser (CURRENTLY BROKEN)
  MuseAI
  MuseScore
  Mux
  ⋮
  MySpace:album
  MySpass
  MyVideoGe
- MyVidster
  Mzaalo
  n-tv.de
  N1Info:article
  ⋮
  njoy:embed
  NobelPrize
  NoicePodcast
- NonkTube
- NoodleMagazine
  NOSNLArticle
  Nova
  NovaEmbed
  ⋮
  NRLTV (CURRENTLY BROKEN)
  nts.live
  ntv.ru
- NubilesPorn
- Nuvid
  NYTimes
  NYTimesArticle
  NYTimesCookingGuide
  ⋮
  pbs
  PBSKids
  PearVideo
- PeekVids
  peer.tv
  PeerTube
  PeerTube:Playlist
  ⋮
  PlayerFm
  PlaySuisse
  Playtvak (CURRENTLY BROKEN)
- PlayVids
  pluralsight
  pluralsight:course
  PlutoTV (CURRENTLY BROKEN)
  ⋮
  polskieradio:podcast:list
  Popcorntimes
  PopcornTV
- Pornbox
- PornerBros
- PornFlip
- PornHub
- PornHubPagedVideoList
- PornHubPlaylist
- PornHubUser
- PornHubUserVideosUpload
- Pornotube
- PornoVoisines (CURRENTLY BROKEN)
- PornoXO (CURRENTLY BROKEN)
- PornTop
- PornTube
- Pr0gramm
  PrankCast
  PrankCastPost
  PremiershipRugby
  ⋮
  RedBullTV
  RedBullTVRrnContent
  Reddit
- RedGifs
- RedGifsSearch
- RedGifsUser
- RedTube
  RENTV (CURRENTLY BROKEN)
  RENTVArticle (CURRENTLY BROKEN)
  Restudy (CURRENTLY BROKEN)
  ⋮
  rtvslo.si
  rtvslo.si:show
  RudoVideo
- Rule34Video
  Rumble
  RumbleChannel
  RumbleEmbed
  ⋮
  ScreenRec
  ScrippsNetworks
  scrippsnetworks:watch
- Scrolller
  sejm (CURRENTLY BROKEN)
  Sen
  SenalColombiaLive (CURRENTLY BROKEN)
  senate.gov
  senate.gov:isvp
  Servus
- Sexu (CURRENTLY BROKEN)
  SeznamZpravy
  SeznamZpravyArticle
  Shahid
  ⋮
  SkyNewsAU
  Slideshare
  SlidesLive
- Slutload
  smotrim
  smotrim:audio
  smotrim:live
  ⋮
  southparkstudios.nu
  SovietsCloset
  SovietsClosetPlaylist
- SpankBang
- SpankBangPlaylist
  Spiegel
  Sport5
  SportBox (CURRENTLY BROKEN)
  ⋮
  Streamable
  StreamCZ
  StreetVoice
- Stripchat
  stv:player
  stvr
  Subsplash
  subsplash:playlist
  Substack
- SunPorno
  sverigesradio:episode
  sverigesradio:publication
  svt:page
  ⋮
  TheWeatherChannel
  ThisAmericanLife
  ThisOldHouse
- ThisVid
- ThisVidMember
- ThisVidPlaylist
  ThreeSpeak
  ThreeSpeakUser
  TikTok
  ⋮
  tiktok:user
  TLC
  TMZ
- TNAFlix
- TNAFlixNetworkEmbed
  toggle
  toggo
  tokfm:audition
  ⋮
  ToonGoggles
  tou.tv
  toutiao
- Toypics (CURRENTLY BROKEN)
- ToypicsUser (CURRENTLY BROKEN)
  TravelChannel
  TrtCocukVideo
  TrtWorld
  ⋮
  TruNews
  Truth
  ttinglive
- Tube8 (CURRENTLY BROKEN)
  TubeTuGraz
  TubeTuGrazSeries
  tubitv
  ⋮
  twitter:event
  twitter:shortener
  twitter:spaces
- Txxx
  udemy
  udemy:course
  UDNEmbed
  ⋮
  wykop:post
  wykop:post:comment
  XboxClips
- XHamster
- XHamsterEmbed
- XHamsterUser
  XiaoHongShu
  ximalaya
  ximalaya:album
  Xinpianchang
  XMinus (CURRENTLY BROKEN)
- XNXX
- XVideos
- xvideos:quickies
- XXXYMovies
  yahoo
  yahoo:japannews
  yahoo:search
  ⋮
  YappyProfile
  yfanefa
  YleAreena
- YouJizz
  youku
  youku:show
  YouNowChannel
  YouNowLive
  YouNowMoment
- YouPorn
- YouPornCategory
- YouPornChannel
- YouPornCollection
- YouPornStar
- YouPornTag
- YouPornVideos
  youtube
  youtube:clip
  youtube:consent
  ⋮
  zdf
  zdf:channel
  ZeeNews (CURRENTLY BROKEN)
- ZenPorn
  ZetlandDKArticle
  Zhihu
  zingmp3
  ⋮
```
