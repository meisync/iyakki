# Plan: the GPIO and CAN app for the Raspberry Pi 5 (I2C, digital with interrupts, analog, PWM, CAN FD, CANivore, triggers)

**For:** the owner, who will test on a Raspberry Pi 5, and whoever builds it. **You will get:** what is asked, what exists, the slices in order with what you can test after each, and what I need from you.

## What is asked (owner, 2026-11-26)

A GPIO app for the Pi: I2C, digital pins with interrupts, analog, PWM and more. An interrupt must be able to **start a workflow** by configuration, and to **launch an app with parameters**. Test on the real board, perhaps next week.

## What exists

* Row F-GPIO-01 (planned, 0/0): the core facet over `/dev/gpiochipN`, a page, chat tools. Nothing is written. Plan: `ARM-BOOT-AND-ROBOTICS-PLAN.md` part B2.
* The workflow engine (`iyakki-flow`) already starts flows from cron, intervals, file changes, webhooks and **named events** (F-FLOW-08, F-FLOW-15). An interrupt can therefore be one more source of a named event; no new engine is needed.
* The Pi 5 boots IYAKKI from the direct-boot card (`config.txt`, device tree); the GPIO header on the Pi 5 is on the RP1 chip (`/dev/gpiochip4` on current kernels; the chip name, not the number, is the key).

## Design (small, in the core, everything by permission)

1. **Core facet `GpioFacet`** (one module in the shared core access, no copies in tiles): list chips and lines with names, read, write, set pull and drive, **watch edges** (rising, falling, both, with debounce), all over the kernel's character device (`/dev/gpiochipN` v2 uAPI, `poll` on the line request fd). No library: the ioctls are a few structs.
2. **I2C**: `/dev/i2c-N` (`I2C_RDWR`, `I2C_SLAVE`): scan, read register, write register, with a per-address allow list the person grants; a small table of known sensors (names only) for a friendly scan.
3. **Analog**: the Pi has no ADC on the header; read through an IIO device (I2C ADC such as ADS1115, SPI MCP3008) through `/sys/bus/iio`. The page shows the value and a unit.
4. **PWM**: the Pi 5 hardware PWM (device tree overlay `pwm-2chan`, `/sys/class/pwm`): frequency, duty, enable. Servo helper (50 Hz, 1 to 2 ms).
5. **Bindings** (the heart of the ask): a configuration file `gpio-bindings.json` per account. One binding = a line (or I2C threshold, or analog threshold) + an edge or condition + debounce + an **action**:
   * `event`: emit a named event `gpio.<name>` (any flow with that named-event trigger starts, with the value, the line, the time as inputs);
   * `flow`: start a flow by id with parameters (a template over the inputs: `{{ value }}`, `{{ line }}`, `{{ time }}`);
   * `app`: open a tile app with parameters (the same way `dev open` and chat do, through the core: the app receives the parameters as its start arguments);
   * `chat`: ask the assistant (its approvals still apply).
   The interrupt map is set **in the app** (Bindings page): pick the source (a pin and edge, an I2C or analog threshold, a CAN frame), pick the action, fill in the parameters, press Test now, save. No file editing is needed (the file is what the page writes). The action list may also get a `job` kind, a k3s Job started in the account's own namespace (see F-K8S-32), if the owner means "workload" in that sense; to be confirmed.
   A binding runs under the account that created it; an action that needs a permission asks as it would for the person, or fails visibly (the permission card, F-FLOW-36). Rate limit per binding (default 10 a second, 1 a second for `app`), and a safe default: bindings are off until the person turns the GPIO app on.
6. **The GPIO app (a tile)** on the UI SDK: Pins (live state of every header line by its name, set, pull, watch), I2C (scan, read, write), Analog, PWM, Bindings (list, add, test now, log of firings). One Back button, like the rest (F-SHELL-67).
7. **Quick install / preparation**: a button that writes the lines the board needs (`dtparam=i2c_arm=on`, `dtoverlay=pwm-2chan`, `dtparam=spi=on`) into the card's `config.txt` through the same path as the boot menu, then asks to restart.
8. **Chat tools**: `gpio_list`, `gpio_read`, `gpio_set` (asks), `gpio_watch` (asks), `gpio_binding_add` (asks), `gpio_i2c_scan`, `gpio_i2c_read`, `gpio_i2c_write` (asks), `gpio_analog_read`, `gpio_pwm` (asks), `gpio_prepare` (asks).
9. **Fake for tests**: an in-memory chip that raises edges on demand, so the bindings, the debounce and the actions are tested without a board; the same module runs against `gpio-mockup` in QEMU where the kernel has it.

## Slices, and what you can test after each

| Slice | Content | Test on the Pi |
| --- | --- | --- |
| G1 | `GpioFacet`: chips, lines, read, write, pull; the Pins page; chat read/set; board preparation for `config.txt` | an LED on a line toggles from the app and from chat; a switch shows its state |
| G2 | Edge watch with debounce; bindings file; `event` and `flow` actions; the Bindings page with the firing log | a button press starts a flow (a flow that sends a notification or writes a line) |
| G3 | `app` action with parameters; `chat` action; rate limits and permission cards | a button press opens an app (for example the Browser at a page, or the Camera) with parameters |
| G4 | I2C scan, read, write; known-sensor names; I2C threshold as a binding source | a sensor (for example a BME280 or a PCF8574) answers a scan and shows readings |
| G5 | PWM and the servo helper; analog through an IIO ADC; analog threshold bindings | a dimmed LED, a servo moves; an ADC channel shows a value |

Order of work: G1 and G2 first (they carry the owner's ask), G3 with them if the review is quick, then G4, then G5. Each slice ends with fake tests, the matrix rows, and a short checklist for the real board.

## CAN FD and the CANivore (added 2026-11-26)

Owner: the Pi 5 plan includes CAN FD and the CANivore (the CTRE USB to CAN FD adapter). Row F-CAN-01 already describes the tool; this plan puts it on the same line as GPIO so one binding source list covers both.

* **Interface.** The adapter appears as a SocketCAN interface (`can0`). The CANivore is believed to work through the in-tree `gs_usb` driver; that is **not confirmed** until a real one is plugged in (the kernel fragment now carries `CAN_GS_USB`, `CAN_PEAK_USB`, `CAN_MCP251XFD` and the CAN core as modules, KI-1048's rebuild covers them). If a CANivore needs its own driver, the work for that adapter is parked and the other adapters still work. The Pi 5 also takes an SPI CAN FD HAT (MCP2518FD) through a device tree overlay line that the board preparation button writes.
* **Core facet `CanFacet`** (shared core access, with a fake and a virtual `vcan` for tests): list interfaces, bitrate and CAN FD data bitrate, up and down (asks), send a frame (asks, names the id and the bytes: a frame can move a motor), receive and log with an id filter, bounded.
* **Bindings.** A received frame (id, mask, data pattern) is one more binding source beside GPIO edges: the same actions (named event `can.<name>`, start a flow, open an app with parameters, ask the chat). Sending a frame is a flow node and a chat tool, never silent.
* **Page.** A CAN page in the same app: interfaces, a live frame view, a send form, a log that can be saved as a file.
* **What this does not do.** It does not speak the vendor's motor protocol (CTRE Phoenix): that needs the vendor's own library and licence terms; raw frames are what IYAKKI sends and receives, and a vendor library, if the person wants it, is fetched by the person's click and never shipped.
* **Slices.** C1: `CanFacet`, vcan tests, the page, `can_interfaces` and `can_read`; C2: send, configure, log file, frame bindings; C3: hardware check with the owner's CANivore and an MCP2518FD HAT if one is available. C1 and C2 follow G1 and G2 (they share the bindings engine).
* **Owner's hardware (2026-11-26):** both the CAN FD adapter and the CANivore are USB, so no SPI HAT and no overlay line are needed for the first test; the MCP2518FD HAT stays an option for later. The CAN FD adapter's model is to be named (the driver depends on it: `gs_usb`, `peak_usb` and others are in the fragment).
* **First check, 2026-11-26 (this PC, nothing sent to a bus):** the owner's CAN FD adapter is a **CANable 2.0** (USB 16d0:117e, "CANable2 b158aa7", the normaldotcom firmware). It came up as a **serial port** (`ttyACM0`, the `cdc_acm` driver) speaking **SLCAN** (text commands), not as a `can0` interface: that firmware is the serial variant. The Linux `slcan` driver does not do CAN FD, and `gs_usb` (which does) needs the other firmware of the same hardware (the "candlelight" build), which the person flashes with the vendor's DFU tool. Two ways, both can exist: (a) the person flashes candlelight, the adapter becomes `can0` through `gs_usb` with full CAN FD (the kernel modules are in the fragment); (b) IYAKKI speaks SLCAN itself over the serial port (an in-house parser, CAN FD frames included as far as the firmware supports them), no flashing and no kernel module. (b) is the first thing to try because it needs nothing from the person; (a) is the better long-term path for speed and bit-exact timing. `CAN_SLCAN` is now in the fragment too.
* **Decision (owner, 2026-11-26): implement CAN next week with both backends**, `can0` (SocketCAN, through `gs_usb` and the others) and SLCAN over a serial port (in house), behind one `CanFacet`; the page shows which backend an interface uses and whether it does CAN FD. The owner will put a motor controller or a CTRE Pigeon gyro on the bus for the test.
* **What the Pigeon and the motor can and cannot show.** Both send **status frames by themselves** (a Pigeon 2 broadcasts its status periodically), so the live view will show their ids and bytes with rates and counts, and a recording can be saved and replayed. **Decoding** those frames (yaw, current, and the commands that move a motor) is the vendor's protocol (CTRE Phoenix), which is not published as a spec we can ship; IYAKKI shows raw frames and lets the person name an id, a byte range and a scale (a small per-id signal table the person writes, for example "0x0A041400 bytes 0..3 signed, 1/32768 degrees") so a decoded value can feed a binding. Driving a motor needs the vendor library or reverse-engineered commands, which is out of scope: sending frames stays raw and asks every time.
* **For the owner to bring:** the CANivore (and its firmware state: it may need a one-time update with the vendor's tool, by the person), a second CAN node or a termination resistor and a cable, and what should be on the bus to talk to.

## Realistic timing

Started Monday, with agents on separate branches and the fake tests as the base: G1 to G3 ready for a card on Wednesday or Thursday next week, G4 and G5 the week after. The first card needs a new Pi 5 image (the Pi 5 kernel also needs the control-group fragment fix, KI-1048, so the same rebuild covers it).

## What I need from you

1. What you will wire: an LED, a push button, an I2C sensor (which), a servo or ADC. I will write the checklist around that.
2. ~~Pi 5 model and card~~ Answered 2026-11-26: the Pi 5 with 16 GB RAM that was tested on 2026-11-25, with the direct-boot card that booted to the sign-in.
3. Whether `app` bindings should be allowed to open any tile app or only a list you grant (default: a list).
4. Where the Pi sits (network, so the developer-mode pairing works).

## Not in this plan

CAN FD (F-CAN-01), the stereo camera, the KV260's programmable logic GPIO, other boards, hot-plug of the HAT (an EEPROM detection).
