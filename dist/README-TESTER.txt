svet-tester @VERSION@ (commit @COMMIT@)
--------------------------------------

Thank you for testing the voxel engine. This archive holds two programs and their data:

  svet-tester   the launcher: a small window with a menu
  flythrough    the engine's test scene viewer, which the launcher starts for each run
  assets        the viewer's material table, its voxel models and its structures

Keep the three in the same folder. Nothing is installed, and nothing is sent anywhere: you send
the report yourself (see "Sending the report").


Running it
----------

Linux:    unpack the archive, open a terminal in the folder and run ./svet-tester
Windows:  unpack the zip (right-click, "Extract All"), open the folder and run svet-tester.exe
macOS:    unpack the archive, open Terminal in the folder, run `xattr -cr .` once to clear
          Gatekeeper quarantine, and run ./svet-tester

Windows warns about an unrecognised app ("Windows protected your PC"), because the programs
are not code-signed. Click "More info", then "Run anyway". On macOS, archives are ad-hoc
signed rather than notarised; running `xattr -cr .` in the unpacked folder clears the browser
quarantine attribute so macOS lets the binaries start.


The menu
--------

Arrow keys move and change, Enter chooses; or press a row's number.

  1 scene           cave (a streamed cave), showcase (a lit hall), castle (in a
                    cave), outdoor (hills and trees under the sky, then a cave),
                    woods (a glade and a grove of giant trees), ruins (a canyon
                    with a lake and overgrown ruins)
  2 mode            benchmark (a fixed flight, the same on every machine, then it closes)
                    or tour (the flight loops; move or look to fly yourself); the
                    headlamp is off in both
  3 output          1280x720, 1920x1080, or your display's size
  4 profile         floor (drawn at half size and upscaled), portable (720p class:
                    fewer lights and layers), performance (as floor, at any output
                    size), high (drawn at full size; for a fast graphics card, not a
                    laptop's built-in one) or rich (floor with richer colour, for the
                    same fast card)
  5 run             runs the scene in a second window
  6 run all benchmarks   the six scenes one after the other (about 11 minutes on a fast
                    machine: 7 of flight, the rest loading; up to 25 on a slow one)
  7 save report     packs everything into one zip and shows where it is
  8 open report folder
  9 quit            (Esc does the same)

The best help: "run all benchmarks", then "save report", then send the zip. A free flight in
each scene ("tour", then move) tells us how it feels; say so in your message.

The run's window opens in front of the launcher (on some Linux desktops behind it; look for
a second window). It shows a loading screen first: a turning cube, a bar, the scene and what
is loading; Esc ends the run there too. The launcher shows "running" until the run ends, then
the run's row, with its load time ("load 7.4 s").

In the outdoor, woods and ruins scenes a benchmark does not fly at once. The camera stands at
the start while the distant land loads, and the top-left corner counts: "far field filling
12 s, benchmark next". On a fast machine that takes from 10 seconds (outdoor) to 2 minutes
(ruins); a slower one needs longer, and after 5 minutes the flight starts whatever has loaded.
The wait is not part of the frame times: the flight and its clock start when it ends. The
run's row shows it after the load time ("load 7.4 s, far 31 s"; "far 300 s (timed out)" if the
5 minutes ran out). A tour starts at once, so in a tour you see the distance fill in as you
fly.


Keys in a run
-------------

  W A S D            move           Space / C   up / down     Shift   faster
  mouse              look
  left click         dig (free flight only)
  T                  resume the tour after you flew yourself
  F1                 show or hide the help panel
  Esc                end the run (a benchmark ended early is marked "aborted")

A benchmark flies by itself; only Esc does anything there.

The run's top-left corner shows the frame rate under the run's own row, for example
"fps 59.9  frame 16.7 ms p99 18.2": frames per second, the median frame time and the 99th
percentile (the slowest 1 in 100 frames), over the last 240 frames. The report holds the
whole run's figures.


What the report holds
---------------------

The report is a folder named svet-report-<version>-<os>-<date and time in UTC>, saved as a
zip next to it, under "reports" in this folder (or in your system's temporary folder if this
folder is not writable). The launcher's window shows both paths.

  system.json   your operating system and its version, the CPU model and its core count,
                the total memory, your displays' size and refresh rate, and every graphics
                adapter: its name, vendor and device numbers, driver and driver version, and
                the limits the engine asks of it
  tester.log    each command the launcher ran and how it ended
  runs/NN-<scene>-<mode>/log.txt    everything the run printed
  runs/NN-<scene>-<mode>/run.json   the run's frame times (median, 95th and 99th percentile,
                worst), the resolution, whether the headlamp was on, the adapter, the peak
                memory, the load time and each loading stage's, a benchmark's wait for
                the distant land (how long, and whether it timed out), and how it ended

It holds no user name, no computer name, no file paths from your home folder and no serial
numbers. Every file is plain text: open any of them before you send them.


Sending the report
------------------

Attach the svet-report-....zip to an email or a message to the person who sent you this
archive. If a run failed, the launcher shows its last lines in red; the zip has the whole log.


Known issues
------------

We know about these; no need to report them, though a note on how bad they look helps.

  While a scene is still loading, its light is not right yet. In the woods, trees under the
  canopy near you can be black and trees in the middle distance pale, until the light
  settles. In the ruins, shadows can lie in long parallel stripes across the slopes and the
  lake, and the lake can look flat and dark. A benchmark's wait hides most of this; a tour
  shows it.

  Far away, near the edge of what is drawn, the land is built from larger blocks, and single
  blocks can show as cubes.


What it needs
-------------

  A 64-bit machine (x86_64 on Linux/Windows; Apple Silicon or Intel on macOS) and a graphics
  card with up-to-date drivers.

  Linux:    a Vulkan driver (Mesa's RADV or ANV, or NVIDIA's) and the Vulkan loader
            (libvulkan.so.1, package "libvulkan1" or "vulkan-icd-loader"); ALSA (libasound.so.2)
            and udev (libudev.so.1), which every desktop has; Wayland or X11. The programs
            need glibc @GLIBC_FLOOR@ or later. Release archives are built on Ubuntu 22.04,
            so Ubuntu 22.04, Debian 12, Fedora 36 and newer releases run them.
  Windows:  Windows 10 or 11 with a DirectX 12 or Vulkan driver.
  macOS:    macOS 13 (Ventura) or later on Apple Silicon (macos-aarch64) or Intel
            (macos-x86_64) with Metal; no extra drivers or libraries are needed.

Licences: the engine is MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE); the libraries it
uses are listed with their licences in THIRD-PARTY-NOTICES.txt.
Elevation data: the Upper Khumbu DEM tile (`apps/nepal/assets/khumbu_dem.bin`) is derived
from NASA JPL / USGS NASADEM_HGT v001 (1-arcsecond SRTM), a US Government work in the
Public Domain (17 U.S.C. § 105).
Lunar data: the near-side lunar albedo and relief map (`crates/svet-render/assets/moon_lro_256.bin`)
is derived from NASA GSFC Scientific Visualization Studio CGI Moon Kit (SVS 4720, LRO WAC
color & LOLA elevation), a US Government work in the Public Domain (17 U.S.C. § 105).
