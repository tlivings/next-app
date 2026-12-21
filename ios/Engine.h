void next_engine_check(void);
void next_platform_step(const char *directory, int step);
void next_pairing_code(const char *peer, char code[13]);
int next_replica(const char *directory, const unsigned char *public_key,
                 const unsigned char *private_key, const char *action, const char *ticket,
                 _Bool (*cancelled)(void));
