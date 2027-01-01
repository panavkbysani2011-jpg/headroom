<a href="https://headroom-windows.vercel.app"><img src="art/hero.svg" width="100%" alt="Headroom finds out why your laptop is slow, and makes room before it stands still. Free and open source, for Windows 11."></a>

<p>
<a href="https://headroom-windows.vercel.app/download"><img src="art/download.svg" height="52" alt="Download for Windows"></a>&nbsp;
<a href="https://headroom-windows.vercel.app/#film"><img src="art/film.svg" height="52" alt="Watch the film"></a>
</p>

Every open app takes a piece of your laptop's memory. When nothing is left, everything waits. Headroom sees that coming, asks
the apps in the background to give back what they do not use, and tells you in plain words what happened. It is one program,
written in Rust, and it works without an account.

<a href="https://headroom-windows.vercel.app/#film"><img src="art/film.webp" width="100%" alt="Moments from the film: apps pile up on a small character made of dots, until there is no room left. Then the lid lifts"></a>

## Everything it does, in 8 minutes

<a href="https://panavkbysani2011-jpg.github.io/headroom/"><img src="art/long-film.webp" width="100%" alt="Start the long video: every part of Headroom, one after the other"></a>

Why laptops get slow, what each part of Headroom does about it, how the parts that learn work, and what was measured. Press the
picture to [watch it](https://panavkbysani2011-jpg.github.io/headroom/). It shows the real pages with sample readings. Some of them look a little
different by now.

## Say what you want

Type it the way you would say it. Headroom does it, or shows you a plan first, and takes it back when you change your mind.

| You say | It does |
|---|---|
| `make the battery last longer` | a plan with every step on it, one button, one Undo |
| `let word go first` | everything else waits for Word |
| `from 10 pm to 7 am send no messages` | a rule that works from then on |
| `why was it slow yesterday at 4?` | the minutes around it, and what was behind them |
| `which devices are in my wifi?` | reads the list at that moment |
| `undo that` | puts it back |

The understanding is built in: a small model and a language network that run on your laptop. No question is sent anywhere.

<img src="art/app-home.webp" width="49%" alt="Home: your laptop is coping well, 3.2 GB free"> <img src="art/app-why.webp" width="49%" alt="Why is it slow: the cause, how sure it is, and everything that was checked">

## A look inside

| | |
|---|---|
| <img src="art/app-plan.webp" alt="A plan with three steps and one button, made from one sentence"><br>**One sentence, one plan.** You see every step before it happens. | <img src="art/app-rules.webp" alt="A list of rules, each with a switch"><br>**Your own rules.** When this happens, do that. Also only on certain days. |
| <img src="art/app-check.webp" alt="Check the whole laptop: two things are worth doing"><br>**Check the whole laptop.** Speed, battery, space, internet and safety. | <img src="art/app-space.webp" alt="A map of files, the largest boxes hold the most"><br>**What takes up space.** The larger the box, the more is in it. |
| <img src="art/app-battery.webp" alt="Battery: how full it is and what uses it"><br>**Battery.** Who used it up, and how much it still holds. | <img src="art/app-network.webp" alt="The way from the laptop to the router and the internet"><br>**Internet.** Which link of the way is slow. |
| <img src="art/app-crashes.webp" alt="Crashes of the last 30 days, compared with each other"><br>**Crashes.** What they have in common, and what to do. | <img src="art/app-look.webp" alt="Six looks, colours, spacing and corners"><br>**Your look.** Colours, letters, size, and less movement. |

All pictures show sample readings.

It can also remove apps that came with Windows, show the speed of each core and of the graphics chip, free memory from a small
window with Windows + Alt + C, and tell you when there is a newer version.

## Does it help?

<img src="art/race.svg" width="100%" alt="From the click until the app answered, at real speed: 0.22 seconds with Headroom, 1.22 seconds without">

This is the middle one of 387 openings each, when Headroom may open apps early. A test program with habits used the laptop, and
it was one laptop with 8 GB. Real people are less regular, so yours will differ.

## What it will not do

- **It never touches your documents and pictures by itself.** Automatic cleaning only takes old temporary files, and keeps them for
  7 more days first.
- **What it changes, it can put back.** Every change is written down before it is made, and `headroom --restore` undoes them all.
  What cannot be undone, such as removing an app or a repair by Windows, needs a click of its own and says so.
- **It never sends anything private.** Sharing a few measurements is switched on, the first start shows exactly what they are, and
  one click switches it off. Nothing is sent before that page. Signing in is your choice.
- **It leaves Windows alone.** Programs that Windows needs, and security programs, are never slowed down or paused.

## Good to know

Headroom is not signed, so Windows warns when you open the installer. It was tested on one laptop with Windows 11, and it
should run on Windows 10 version 22H2. Save your work before you try it for the first time.

## Build it yourself

You need [Rust](https://rustup.rs) with the `x86_64-pc-windows-gnu` toolchain and the
[WinLibs](https://winlibs.com) C tools on your path.

```powershell
cd app
cargo run --release
cargo test
```

The screens are compiled into one large piece of code, so the first build takes a while and about 7 GB of memory.

| Folder | What is in it |
|---|---|
| [`app/crates/headroom`](app/crates/headroom) | the window, the icon beside the clock, and the help in the background |
| [`app/crates/headroom-core`](app/crates/headroom-core) | all decisions, without a single call to Windows, so all of it can be tested |
| [`app/crates/headroom-win`](app/crates/headroom-win) | the only part that talks to Windows |
| [`app/crates/headroom-store`](app/crates/headroom-store) | the list of changes, for Undo |
| [`app/crates/headroom-net`](app/crates/headroom-net) | the language network behind the ask box |
| [`app/crates/headroom-lab`](app/crates/headroom-lab) | causes trouble on purpose, to measure what helps |
| [`app/DESIGN.md`](app/DESIGN.md) | colours and sizes |
| [`website`](website) | headroom-windows.vercel.app |
| [`film`](film) | the long video |

## Code signing policy

**The program is not signed yet.** [SignPath Foundation](https://signpath.org), which signs open source programs for free, said
that Headroom is not known well enough yet, and that we may apply again later. Once there is a signature, these rules hold:

- **What is signed:** only the program that [GitHub builds and tests](.github/workflows/build.yml) from the source code of a
  version in this repository. Nothing that was made on a laptop, and nothing by other people.
- **Committer, reviewer and approver:** [the owner of this repository](https://github.com/panavkbysani2011-jpg/). Every signature is approved by hand.
  Changes from others are read before they are taken in.
- **Privacy policy:** [what Headroom sends, and how to switch it off](https://headroom-windows.vercel.app/privacy). The choice is
  there while installing, and nothing is sent before the first start has shown which numbers it is.
- **Changes to the laptop:** they are listed under Changes made, and can be taken back. Removing Headroom takes them back first.

## Licence

[GPL 3.0](LICENSE), without a warranty. The window is made with [Slint](https://slint.dev). The letters are
[Geist](https://github.com/vercel/geist-font), under the Open Font License. The real questions used to teach and to test the ask
box are titles from [Super User](https://superuser.com) by its users, under CC BY-SA 4.0, and each one carries its number.
The language network is described in [its own licence file](app/crates/headroom-net/net-licence.txt). Not connected to Microsoft.
