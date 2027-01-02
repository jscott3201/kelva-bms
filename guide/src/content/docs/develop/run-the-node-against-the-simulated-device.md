---
title: Run the node against the simulated device
description: Run the node and a simulated BACnet device on one machine, and see a value, a fault, a command and its release.
---

You can run the node on your own machine against a simulated BACnet device. Then you see each part of
the node work: a value from the device, a fault on the stream, a command in slot 8 and its release.

:::caution[For the simulator only]
There is no sign-in yet, so this version is for the simulated device and not for a real building. Every
address on this page is on loopback. The device and the node's API answer only programs on the same
machine.
:::

## Before you start

- Install git, a C compiler, curl and `uuidgen`. On Debian and Ubuntu, this line installs them:

  ```bash
  sudo apt update && sudo apt install git build-essential curl uuid-runtime
  ```

- Install the toolchain and [fetch the source](/develop/build-from-source/#fetch-the-source), as
  [Build from source](/develop/build-from-source/) says.
- Open four terminals, each in the root of the repository. They are for the device, the node, the stream
  and your requests.
- Make sure that nothing else uses UDP ports 47809 and 47810 or TCP port 8470 on `127.0.0.1`.
  [If a port is taken](#if-a-port-is-taken) says what to change.

## The simulated device

The device is one supply fan controller, BACnet device 1001. It has these points:

| Object | Name | What it does |
| --- | --- | --- |
| `binary-output 1` | Supply fan command | Starts the fan. It can be commanded, and is `inactive` until something writes it. |
| `binary-input 1` | Supply fan status | Proves that the fan runs. It follows the command within 0.1 seconds, unless you hold it off. |
| `analog-input 1` | Supply air temperature | Reads 13.0 °C. |
| `analog-value 1` | Supply air temperature setpoint | It can be commanded, and is 13.0 °C while no slot holds a value. |
| `binary-input 2` | Freezestat | Stays `inactive`. |

`active` means on, and `inactive` means off. While the device runs, you type these commands into its
terminal:

| Command | What it does |
| --- | --- |
| `fail` | Holds the fan status off. The fan does not prove, whatever its command. |
| `recover` | Lets the fan status follow the fan command again. |
| `show` | Prints every point, its value and the priority slots in use. |
| `help` | Prints the commands. |
| `stop` | Stops the device. Ctrl+C does the same. |

## Start the device

1. Start the device in the first terminal:

   ```bash
   cargo run -p kelva-bench-device
   ```

2. Wait for `The simulated device runs.` Below it are the address, the instance and the points:

   ```text
   The simulated device runs.
   address   127.0.0.1:47809
   instance  1001
   points:
     binary-output 1  Supply fan command               inactive               slots in use: none
     binary-input 1   Supply fan status                inactive               follows the fan command
     analog-input 1   Supply air temperature           13.0 degrees Celsius
     analog-value 1   Supply air temperature setpoint  13.0 degrees Celsius   slots in use: none
     binary-input 2   Freezestat                       inactive
   ```

Leave the device running. To see its options, such as another port, run
`cargo run -p kelva-bench-device -- --help`. If you give it another `--port` or `--instance`, use the
same in `[device]` of the node's file: the port in `address`, and the number in `instance`.

## Write and check the configuration file

The repository has a configuration file for this device, `bench/crates/kelva-bench-device/node.toml`. Its
addresses are all on loopback: the device at `127.0.0.1:47809`, the node at `127.0.0.1:47810` and the API at
`127.0.0.1:8470`. Its ids are for the simulator only: two sites must never share an id.

1. Make a folder for the node's file and store in the second terminal. This one is in the repository's
   `target` folder, which Git ignores:

   ```bash
   FOLDER="$PWD/target/kelva-simulator"
   mkdir -p "$FOLDER"
   ```

2. Write a copy of the file into that folder, with the store in it:

   ```bash
   sed "s|^path = .*|path = \"$FOLDER/node.db\"|" bench/crates/kelva-bench-device/node.toml > "$FOLDER/node.toml"
   ```

3. Open `node.toml` in that folder with an editor.
4. Confirm the level table, so that the node may write to the simulated device. Replace the line
   `confirmed = false` with these three, with your name and the time:

   ```toml
   confirmed = true
   confirmed_by = "Ada"
   confirmed_at = 2026-12-20T15:00:00Z
   ```

   The priorities in the file are those of the sample. On a real site you
   [compare them with the site's](/configure/write-the-configuration-file/#confirm-the-command-levels) first.

5. Build the node:

   ```bash
   cargo build -p kelva-node
   ```

6. Check the file:

   ```bash
   target/debug/kelva-node --check "$FOLDER/node.toml"
   ```

   It says that the file `is accepted` and `The level table is confirmed.` Then it lists the defaults that apply. At the
   end it says that there is no store yet, and that the first start makes it and publishes the site.

[Write the configuration file](/configure/write-the-configuration-file/) says what each field means.

## Start the node

**What this changes in the building:** the node reads the three points of the simulated device each
5 seconds. It writes nothing by itself.

1. Start the node in the second terminal:

   ```bash
   target/debug/kelva-node --config "$FOLDER/node.toml"
   ```

2. Wait for the line `the API listens api=127.0.0.1:8470`. From then on the API answers.
3. Wait for the line with `device` and `state="online"`. It comes within a few seconds.

[Read the log](/configure/read-the-log/) explains the other lines of the log.

## Read a point

1. List the points in the fourth terminal:

   ```bash
   curl http://127.0.0.1:8470/api/v0/points
   ```

   The answer has the three points of the file, each with `"quality":"ok"`.

2. Read the supply air temperature by its id:

   ```bash
   curl http://127.0.0.1:8470/api/v0/points/pt_01ma9z4tzdwwnktmpyyg6ty3c8
   ```

   The device's value is in `state`, with its unit:

   ```json
   "state": {
     "quality": "ok",
     "value": {
       "kind": "number",
       "number": 13.0,
       "unit": { "code": "DEG_C", "scale": "absolute" }
     },
     "age_ms": 1038,
     "unit_stated": false
   }
   ```

[Read points and follow the stream](/api/read-points-and-follow-the-stream/) explains each field.

## Follow the fault events

The node runs one fault rule, AHU-0039. It reports a fault when the fan is commanded on and does not prove
for 15 seconds.

1. Open the fault events of the stream in the third terminal:

   ```bash
   curl -sN http://127.0.0.1:8470/api/v0/stream | grep --line-buffered -A1 '^event: fault_event'
   ```

   It shows something only when the rule says something new. Soon after the node starts, that can be its
   first answers: `not_evaluated` while it warms up, then `clear`.

2. Leave it open. To see every message of the stream instead, run `curl` without `grep`.

## Command the fan, and make it fail

**What this changes in the building:** the fan of the simulated device starts. The node writes at the level
`operator`, which is priority 8 in this file. To undo it, [release the command](#release-the-command).

1. Command the fan on for one hour in the fourth terminal:

   ```bash
   KEY=$(uuidgen)
   curl http://127.0.0.1:8470/api/v0/points/pt_01ma9z4tzak7618tgq5xwq8cvj/commands \
     -H "Content-Type: application/json" \
     -H "Idempotency-Key: $KEY" \
     -d '{
       "value": { "kind": "boolean", "boolean": true },
       "level": "operator",
       "by": "Ada",
       "reason": "Try the node on the simulated device.",
       "ends": { "after_ms": 3600000 }
     }'
   ```

2. Look for `"outcome":{"is":"applied"}` and `"priority":8` in the answer.
3. Note the `id` of the answer, which begins with `cl_`. You release the command with it.
4. Type `show` in the first terminal. The node's value is in slot 8, and the fan proves:

   ```text
   points:
     binary-output 1  Supply fan command               active                 slots in use: 8 active
     binary-input 1   Supply fan status                active                 follows the fan command
     analog-input 1   Supply air temperature           13.0 degrees Celsius
     analog-value 1   Supply air temperature setpoint  13.0 degrees Celsius   slots in use: none
     binary-input 2   Freezestat                       inactive
   ```

5. Type `fail`. The fan status goes off, and the command stays on.
6. Watch the third terminal. Within about 25 seconds a fault event arrives:

   ```text
   event: fault_event
   data: {"at":"2026-12-20T14:57:43.380776Z","now":{"is":"known","answer":{"says":"fault", ...
   ```

   The node reads the fan status each 5 seconds. The rule waits 15 seconds for the fan to prove, and it
   runs each 5 seconds.

7. Type `recover` in the first terminal. The fan proves again. Within about 5 seconds the third terminal
   shows an event whose answer `says` `clear`.

[Command a point and release it](/api/command-a-point/) explains the answer of a command.

## Release the command

**What this changes in the building:** the node empties slot 8. The fan command falls back to `inactive`, the
default of the device, and the fan stops.

1. Set `CLAIM` to the `id` of your claim in the fourth terminal:

   ```bash
   CLAIM=cl_01ma9z9p75r3njtz9kk3tsrty8
   ```

2. Release the claim:

   ```bash
   curl http://127.0.0.1:8470/api/v0/claims/$CLAIM/release \
     -H "Content-Type: application/json" \
     -d '{ "by": "Ada" }'
   ```

3. Look for `"state":{"is":"over","cause":"released"}` in the answer.
4. Type `show` in the first terminal. The fan command is `inactive`, with `slots in use: none`.

## Stop the node and the device

1. Press Ctrl+C in the second terminal.
2. Wait for the line `the node has stopped`. It ends with `claims_left=0`: as far as the node knows, no command of
   its own is left on the device.
3. Read the exit code of the node:

   ```bash
   echo $?
   ```

   `0` means that every part stopped in order and, as far as the node knows, no command of its own is left on the
   device.
   [Run the node and stop it](/configure/run-and-stop-the-node/#exit-codes) lists the others.

4. Type `stop` in the first terminal. The device says `The simulated device has stopped.` The stream in the
   third terminal has ended with the node.

If you stop the node while it still holds the fan, it releases the claim before it ends.

## If a port is taken

- **The device's port:** the device does not start. It says `the device does not start`, and that the UDP
  port is in use. Start it with another port, such as `cargo run -p kelva-bench-device -- --port 47811`.
  Then set `address` in `[device]` to `127.0.0.1:47811`.
- **The port of the API:** the node does not start. It says `the node does not start`, with
  `it cannot take the port of its API`. Change `address` in `[api]`, and use the new port in every `curl`
  command.
- **The node's own UDP port:** the node runs, but its `network` line says `state="down"`, and the device
  stays `not asked`. Stop the node, and change `port` in `[network]`. It must differ from the device's
  port.

Check the file again after each change.
