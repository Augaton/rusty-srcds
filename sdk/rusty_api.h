#ifndef RUSTY_API_H
#define RUSTY_API_H

#include <stdint.h>

#ifdef _WIN32
#define RUSTY_EXPORT __declspec(dllexport)
#else
#define RUSTY_EXPORT __attribute__((visibility("default")))
#endif

#define RUSTY_API_VERSION 1

#define RUSTY_OK 0
#define RUSTY_ERR_ARG -1
#define RUSTY_ERR_THREAD -2
#define RUSTY_ERR_NOT_FOUND -3
#define RUSTY_ERR_DENIED -4
#define RUSTY_ERR_BUFFER -5
#define RUSTY_ERR_UNAVAILABLE -6

#define RUSTY_T_NIL 0
#define RUSTY_T_BOOL 1
#define RUSTY_T_INT 2
#define RUSTY_T_FLOAT 3
#define RUSTY_T_VECTOR 4
#define RUSTY_T_STRING 5

typedef struct RustyValue {
    int kind;
    int64_t i;
    double f;
    float v[3];
    char *s;
    int s_len;
} RustyValue;

typedef struct RustyTrace {
    float fraction;
    float endpos[3];
    float normal[3];
    int entity;
    int startsolid;
    int contents;
    int surface_flags;
} RustyTrace;

typedef struct RustyServerInfo {
    uint64_t tick;
    double curtime;
    double tick_interval;
    int max_players;
    int players;
    int entities;
} RustyServerInfo;

typedef void (*RustyTickFn)(void *user);
typedef void (*RustyCommandFn)(int argc, const char *const *argv, void *user);
typedef void (*RustyVoiceFn)(int talker, float *pcm, int samples, int rate, void *user);

typedef struct RustyApi {
    uint32_t size;
    uint32_t version;
    const char *(*version_string)(void);
    int (*print)(const char *text);
    int (*server_info)(RustyServerInfo *out);
    int (*cvar_get)(const char *name, char *buf, int len);
    int (*cvar_set)(const char *name, const char *value);
    int (*ent_exists)(int index);
    int (*ent_serial)(int index);
    int (*ent_class)(int index, char *buf, int len);
    int (*ent_get)(int index, const char *key, RustyValue *out);
    int (*ent_set)(int index, const char *key, const RustyValue *value);
    int (*ent_count)(void);
    int (*ent_list)(int *out, int max);
    int (*trace)(const float *start, const float *end, int mask, int ignore_entity, RustyTrace *out);
    int (*player_traffic)(int player_index, uint64_t *out4);
    int (*register_tick)(RustyTickFn fn, void *user);
    int (*unregister_tick)(RustyTickFn fn, void *user);
    int (*register_command)(const char *name, const char *help, RustyCommandFn fn, void *user);
    int (*set_stream_policy)(int index, float distance);
    int (*set_hibernation)(int index, int mode);
    int (*acoustic_loss)(const float *a, const float *b, float *out_db);
    int (*voice_set_level)(int listener, int talker, int level);
    int (*voice_get_level)(int listener, int talker);
    int (*voice_set_hook)(RustyVoiceFn fn, void *user);
} RustyApi;

#endif
