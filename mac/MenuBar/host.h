#include "../Bridge/rules.h"

// Implemented in src/app/host/ffi.rs. All strings are UTF-8 JSON.
void agentsdash_host_start(const char *_Nonnull options, void (*_Nonnull receive)(const char *_Nonnull message));
void agentsdash_host_send(const char *_Nonnull request);
