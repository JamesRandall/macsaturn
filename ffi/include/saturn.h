// The emulator core (Rust) as C: see ffi/src/lib.rs.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/// A console with its debugger and rewind. Use it from one thread at a time.
typedef struct SaturnSession SaturnSession;

/// Clocks a second, as `saturn_run` and `saturn_now` count them.
#define SATURN_HZ 28636364
/// The console's own backup memory, and a cartridge's.
#define SATURN_CARD_SIZE 32768
#define SATURN_CARTRIDGE_SIZE 524288
#define SATURN_THUMB_WIDTH 80
#define SATURN_THUMB_HEIGHT 60

/// With no BIOS (a length of 0) it has MacSaturn's own. NULL if what it's given isn't one, with why in `error` (free it with saturn_string_free).
SaturnSession *saturn_new(const uint8_t *bios, size_t length, char **error);
void saturn_free(SaturnSession *s);
void saturn_string_free(char *s);
void saturn_bytes_free(uint8_t *p, size_t length);

/// Runs for at most so many clocks: 0 it did, 1 a frame ended, 2 the debugger stopped it.
int32_t saturn_run(SaturnSession *s, uint64_t clocks);
uint64_t saturn_now(const SaturnSession *s);
/// The last frame, RGBA, until it next runs. It's to be shown at 4:3, whatever its size.
const uint32_t *saturn_frame(SaturnSession *s, uint32_t *width, uint32_t *height, uint64_t *number);
/// Video memory as a picture (see the "save_picture" command): RGBA; free it with saturn_bytes_free. NULL if there's none.
uint8_t *saturn_picture(const SaturnSession *s, const char *what, const char *arguments, uint32_t *width, uint32_t *height, size_t *length);
double saturn_refresh_rate(const SaturnSession *s);
/// Takes the sound made since last time: 44.1 kHz, left and right. Says how many numbers.
size_t saturn_audio(SaturnSession *s, int16_t *out, size_t max);

/// Port 0 or 1; kind 0 none, 1 pad, 2 3D pad, 3 mouse. Sticks: across, down, left trigger, right trigger; dx and dy are how far a mouse has moved.
void saturn_input(SaturnSession *s, uint32_t port, uint8_t kind, uint16_t buttons, const uint8_t *sticks, int16_t dx, int16_t dy);
/// 0 idle, 1 seeking, 2 reading, 3 playing, 4 open, 5 empty.
int32_t saturn_drive(const SaturnSession *s);

/// Everything else, as JSON: {"ok": …} or {"error": "…"}. With no session, the few that don't need one.
char *saturn_command(SaturnSession *s, const char *name, const char *arguments);
void saturn_peek(const SaturnSession *s, uint32_t address, uint8_t *out, size_t length);
bool saturn_poke(SaturnSession *s, uint32_t address, const uint8_t *data, size_t length);

uint8_t *saturn_save_state(SaturnSession *s, size_t *length);
/// NULL if it worked, or why not.
char *saturn_load_state(SaturnSession *s, const uint8_t *data, size_t length);

/// Backup memory: the console's own (slot 0), or a cartridge's (1), which no bytes takes out.
bool saturn_insert_card(SaturnSession *s, uint32_t slot, const uint8_t *data, size_t length);
/// Goes up whenever it's written to.
uint64_t saturn_card_writes(const SaturnSession *s, uint32_t slot);
/// What's in it: free it with saturn_bytes_free. NULL if there's no such cartridge.
uint8_t *saturn_card(const SaturnSession *s, uint32_t slot, size_t *length);

/// A rewind snapshot's picture, and when it was.
uint64_t saturn_thumbnail(const SaturnSession *s, size_t index, uint32_t *out);
