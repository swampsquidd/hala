================================================================================
 HALA BROWSER 1.0  -  Windows 10 / 11 (64-bit)
 A standalone web browser built around the Servo engine
================================================================================

QUICK START
-----------
1. Double-click HalaBrowser.exe in this folder.
2. Hala Browser opens on its New Tab page. Type a web address (for example
   wikipedia.org) or search words in the bar and press Enter.
3. No installer or administrator rights are needed. Keep the whole folder
   together: HalaBrowser.exe, the engine folder and these documents.

The first launch can take a few seconds while the engine starts.


WHAT IS IN THIS FOLDER
----------------------
HalaBrowser.exe          The launcher you double-click. It starts the engine
                         with your personal profile and the Hala New Tab page.
engine\HalaEngine.exe    The Servo browser engine: the official Servo 0.9.0
                         Windows build (revision e6a7c8e27), with Hala Browser
                         icons, version strings and New Tab page. Engine code
                         is unmodified.
engine\*.dll             Servo runtime libraries (graphics, media, TLS, ...).
engine\resources\        Engine resources plus the Hala New Tab page/artwork.
README.txt               This file.
THIRD-PARTY-NOTICES.txt  Credits and licence notes.
LICENSE-MPL-2.0.txt      Mozilla Public License 2.0 (Servo's licence).


USING HALA BROWSER
------------------
Toolbar at the top of the window:
  <  >          Back / Forward
  Reload        Reload the current page
  Address bar   Type a web address (example.com) or search words, then press
                Enter. Words that are not an address are searched with
                DuckDuckGo.
  Flask icon    (far right) Toggle "experimental prefs": extra web-platform
                features (IndexedDB, IntersectionObserver, WebGL2, container
                queries, backdrop-filter and others). Clicking reloads all
                tabs. Off by default.

Tabs:
  +             Open a new tab (Hala New Tab page)
  New window    Open another browser window (icon to the right of +)
  x on a tab    Close that tab

New Tab page:
  Search box    Searches the web with DuckDuckGo.
  Tiles         Quick links: Google, YouTube, Wikipedia, GitHub, Reddit,
                Instagram, Gmail, Google Maps.
  Theme         The New Tab page follows the Windows app theme (dark or light).

Keyboard shortcuts:
  Ctrl+L or Alt+D        Focus the address bar
  Alt+Left / Alt+Right   Back / Forward
  F5                     Reload
  Ctrl+W                 Close the current tab
  Ctrl+1 ... Ctrl+9      Switch to tab 1-8 / the last tab
  Ctrl+PageUp/PageDown   Previous / next tab
  Esc                    Leave fullscreen when a page is fullscreen

Built-in engine pages (type them in the address bar):
  servo:newtab          Hala New Tab page
  servo:license         licence information for Servo and its libraries
  servo:preferences     current engine preference values
  servo:config          advanced configuration browser

Command line (optional):
  HalaBrowser.exe https://example.com      open a web address directly
  HalaBrowser.exe "C:\path\file.html"      open a local file
  Extra engine options are passed through unchanged, for example
    --enable-experimental-web-platform-features   start with experimental
                                                  features already enabled
    --user-agent "Mozilla/5.0 (...)"              custom user agent string
    --window-size=1280x820                        custom window size
  HalaBrowser.exe is a windowless launcher, so it does not print to a
  terminal. To see the engine's own option list or version, run this from a
  Command Prompt opened in this folder:
    engine\HalaEngine.exe --help
    engine\HalaEngine.exe --version
  You can also create a shortcut to HalaBrowser.exe on your Desktop or
  taskbar: right-click HalaBrowser.exe -> Show more options -> Send to ->
  Desktop (create shortcut).

Profile and privacy:
  Cookies, storage and settings live in
      %LOCALAPPDATA%\HalaBrowser\Profile
  Delete that folder (with Hala Browser closed) to reset the browser
  completely. Hala Browser itself sends no telemetry; the New Tab page
  makes no network requests until you search or open a link. Searches use
  DuckDuckGo.


HONEST COMPATIBILITY NOTES  (PLEASE READ)
-----------------------------------------
Hala Browser runs on Servo, an independent, experimental browser engine
that is NOT Chromium and NOT Firefox. It cannot do everything Chrome can,
and this build does not pretend otherwise. Servo's own download page warns
against logging into your bank with it, and we agree: do not use Hala
Browser for banking, payments or other sensitive accounts.

What we checked (20 December 2026, official Servo 0.9.0 Windows build,
automated headless checks from this machine; sites change often and results
vary by region and network):

  Rendered properly in our checks
    example.com, Wikipedia, Reddit, Instagram, Discord, Facebook, LinkedIn
    (sign-in page), X (sign-in page), Microsoft, Cloudflare, PayPal, BBC
    News, Hacker News, IMDb, Roblox, Pinterest, Booking.com, Internet
    Archive, Mozilla, Twitch, Steam (store front loaded slowly), Zoom
    (landing page), WhatsApp Web (login page), ChatGPT (landing page),
    Claude (sign-in page), DuckDuckGo, Bing, Google home, Google Maps,
    servo.org

  Rendered, but with limits noticed
    * Google Search: results appeared, but the right side of the Arabic
      (right-to-left) results page was cut off in our capture. If Google
      shows an "unusual traffic" check or looks odd, use the address bar
      (DuckDuckGo) or Bing instead.
    * YouTube: header and menus load, but the home feed stays empty and
      video playback is not reliable (no DRM, no proprietary codecs).
    * GitHub: content loads, but the page was still busy when our capture
      timed out.
    * Amazon: shows a "Click the button below to continue shopping"
      interstitial; click the button to continue (not tested past that).
    * Spotify: the player shell loads, but content stays on grey loading
      placeholders; playback needs DRM and is NOT supported.
    * Gmail, Google Docs: redirect to Google's sign-in page, which renders.
      Signing in was not tested and is not recommended.
    * Outlook: page shell loaded, but stayed blank in our check.
    * Twitch, Steam, Mozilla, Microsoft: page content appeared, but the
      automated navigation still reported a timeout afterwards (slow pages).
    * X, ChatGPT, Claude: small third-party "Sign in with Google" overlays
      were partly clipped in our captures.
    * Netflix: showed an error with default settings; with the flask
      button (experimental prefs) the normal landing page appeared.
      Streaming needs DRM and is NOT supported either way.

  Did not work in our checks
    * Airbnb: blank page.
    * NYTimes: blank page.
    * Canva: "Unsupported client" message (blank page with a Chrome user
      agent string too).
    * Stack Overflow: Cloudflare "Just a moment... Performing security
      verification" page. (With a Chrome user-agent string it loaded
      normally - see the user-agent note below.)
    * TikTok: "Page not available".
    * Google Drive: redirected to a marketing page in our check.

  Extra experiment: experimental web-platform features (flask button)
    We re-ran 14 sites with the experimental features enabled. YouTube
    showed a "Try searching to get started" placeholder and Netflix's
    landing page loaded instead of an error, but Discord stopped
    responding and nothing else improved, so the toggle stays OFF by
    default. Try it per site with the flask button if a page looks broken.

  Extra experiment: pretending to be Chrome (--user-agent)
    Sending a Chrome user-agent string made Stack Overflow load, but Canva
    and TikTok still failed, a repeated Google search was sent to Google's
    "unusual traffic" page, and nothing else improved. Hala Browser
    therefore keeps Servo's honest default user agent. If you want to try:
      HalaBrowser.exe --user-agent "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36"

  Not supported at all (engine limits that this launcher cannot fix)
    * DRM streaming (Netflix, Disney+, Prime Video, Spotify playback, ...)
    * Chrome extensions and the Chrome Web Store, Chrome sync, Google
      account integration
    * Chrome-only or Firefox-only browser APIs and parts of complex web
      apps (online office suites, many web games, some social feeds)
    * Anti-bot / fingerprint checks that expect a mainstream browser
      (some Cloudflare, hCaptcha or Google challenges)
    * Some proprietary media codecs; PDF viewing may be limited.
    * Logging in, shopping, banking and uploading files were not tested
      and are not recommended with this experimental engine.

Hala Browser was also not tested with every site on the internet; the list
above is what we actually checked. If a site looks broken, try the flask
button in the toolbar and reload. If it still fails, that site needs a
Chromium or Firefox browser; keep Chrome, Edge or Firefox installed for
those sites. Hala Browser does not replace them for everything.


CREDITS AND LICENCE
-------------------
Engine: Servo 0.9.0 by The Servo Project Developers, Mozilla Public
License 2.0. See THIRD-PARTY-NOTICES.txt and LICENSE-MPL-2.0.txt.
Hala Browser is an unofficial build and is not endorsed by the Servo
Project. Icons, launcher and New Tab page (c) 2026.
================================================================================
