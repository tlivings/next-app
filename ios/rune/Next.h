#include "../Engine.h"
#include <stdint.h>
void * _Nullable next_open(const char * _Nonnull path, void * _Nullable * _Nonnull handle, uint64_t generation, _Bool replica, void (* _Nonnull callback)(uint64_t, const char * _Nonnull));
void next_event(void * _Nonnull handle, const char * _Nonnull event);
void next_release(void * _Nonnull handle);
void next_back(void * _Nonnull handle);
