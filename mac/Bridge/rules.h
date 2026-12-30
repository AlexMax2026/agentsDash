// Implemented in src/app/rules.rs. All strings are UTF-8, and results are JSON.
char *_Nullable agentsdash_model(const char *_Nonnull id);
char *_Nullable agentsdash_tool(const char *_Nonnull name);
char *_Nullable agentsdash_status(const char *_Nonnull status);
// The resident socket path is plain UTF-8. Release it with agentsdash_free.
char *_Nullable agentsdash_host_socket(void);
void agentsdash_free(char *_Nullable text);

// Usage selections borrow contiguous buffers only for the call. NaN means no reading.
#include <stdint.h>
#include <stddef.h>
typedef struct { double tokens, usd; } ADAmount;
typedef struct { intptr_t start, length; ADAmount amount; } ADSlot;
typedef struct { intptr_t from, until; ADAmount amount; } ADBars;
typedef struct { intptr_t time; double used; uint8_t way; } ADPoint;
char *_Nullable agentsdash_usage(void);
// For a report over all computers. The selection moves to the edges of the bars that it touches.
ADBars agentsdash_bars(const ADSlot *_Nullable slots, size_t count, intptr_t from, intptr_t until);
double agentsdash_used(const ADPoint *_Nullable points, size_t count, intptr_t time);
double agentsdash_add_drop(double previous, const ADPoint *_Nullable points, size_t count, intptr_t from, intptr_t until);
