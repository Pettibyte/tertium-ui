/* Versioned native session ABI. The Swift host serializes calls per handle. */
#ifndef TERTIUM_IOS_H
#define TERTIUM_IOS_H

#include <stdint.h>

typedef struct TertiumIOSSession TertiumIOSSession;

/* The app supplies this symbol. A version mismatch or open error returns NULL. */
TertiumIOSSession *tertium_ios_open(uint32_t version);

/* Results are UTF-8 JSON with an Ok or Err field. The host frees them after copying. */
char *tertium_ios_surface(TertiumIOSSession *session);
char *tertium_ios_dispatch(TertiumIOSSession *session, const char *action);
char *tertium_ios_event(TertiumIOSSession *session, const char *event);
char *tertium_ios_recover(TertiumIOSSession *session, uint32_t watermark);

/* Close consumes the handle. Free consumes one response. NULL is a no-op. */
void tertium_ios_close(TertiumIOSSession *session);
void tertium_ios_free(char *response);

#endif
