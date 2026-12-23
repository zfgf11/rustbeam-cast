#ifndef VB_FFI_H
#define VB_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct VbReceiverHandle VbReceiverHandle;
typedef struct VbSenderHandle VbSenderHandle;
typedef struct VbWebShareHandle VbWebShareHandle;

typedef void (*VbFrameCallback)(void *user_data, const uint8_t *bgra_ptr, size_t len, uint16_t width, uint16_t height);
typedef void (*VbEncodedFrameCallback)(void *user_data, const uint8_t *data_ptr, size_t len, uint64_t timestamp_us, bool keyframe);
typedef void (*VbStatsCallback)(void *user_data, double fps, double mbps, uint8_t security_mode);
typedef void (*VbEncoderControlCallback)(void *user_data, uint32_t target_bitrate_kbps, uint16_t target_fps, bool force_keyframe);
typedef void (*VbAudioFrameCallback)(void *user_data, const uint8_t *pcm_ptr, size_t len, uint64_t timestamp_us);
typedef void (*VbSlotFrameCallback)(uint8_t slot, const uint8_t *data, size_t len, uint64_t ts_us, bool keyframe, void *ctx);
typedef void (*VbSlotEventCallback)(uint8_t slot, bool connected, const char *device_name, void *ctx);

enum VbSecurityMode {
    VB_SECURITY_UNENCRYPTED = 0,
    VB_SECURITY_ENCRYPTED = 1,
    VB_SECURITY_QUANTUM_SAFE = 2
};

enum VbAudioTarget {
    VB_AUDIO_RECEIVER_ONLY = 0,
    VB_AUDIO_SENDER_ONLY = 1,
    VB_AUDIO_BOTH = 2,
    VB_AUDIO_MUTED = 3
};

bool vb_opus_supported(void);
bool vb_sender_uses_opus(const VbSenderHandle *handle);
uint16_t vb_protocol_version(void);
char *vb_generate_pairing_uri(const char *host, uint16_t port, const char *receiver_id);
void vb_free_string(char *ptr);
char *vb_discover_receivers_json(uint64_t timeout_ms);

VbReceiverHandle *vb_receiver_start(const char *host, uint16_t tcp_port, uint16_t media_port,
                                    VbFrameCallback on_frame, VbStatsCallback on_stats,
                                    void *user_data);
VbReceiverHandle *vb_receiver_start_encoded(const char *host, uint16_t tcp_port, uint16_t media_port,
                                            VbEncodedFrameCallback on_encoded, VbStatsCallback on_stats,
                                            void *user_data);
char *vb_receiver_pairing_uri(const VbReceiverHandle *handle);
char *vb_receiver_pin(const VbReceiverHandle *handle);
uint16_t vb_receiver_tcp_port(const VbReceiverHandle *handle);
uint16_t vb_receiver_media_port(const VbReceiverHandle *handle);
bool vb_receiver_has_active_client(const VbReceiverHandle *handle);
void vb_receiver_stop(VbReceiverHandle *handle);
void vb_receiver_set_audio_callback(VbReceiverHandle *handle, VbAudioFrameCallback on_audio, void *user_data);
void vb_receiver_set_slot_callbacks(VbReceiverHandle *handle, VbSlotFrameCallback on_slot_frame,
                                    VbSlotEventCallback on_slot_event, void *ctx);

VbSenderHandle *vb_sender_connect(const char *uri, uint16_t media_port, uint8_t security_mode,
                                  uint16_t width, uint16_t height, uint16_t fps);
int32_t vb_sender_push_bgra_frame(VbSenderHandle *handle, const uint8_t *bgra_ptr, size_t len,
                                  uint16_t width, uint16_t height, uint64_t timestamp_us);
int32_t vb_sender_push_encoded_frame(VbSenderHandle *handle, const uint8_t *data_ptr, size_t len,
                                     uint64_t timestamp_us, bool keyframe);
int32_t vb_sender_push_audio_frame(VbSenderHandle *handle, const uint8_t *pcm_ptr, size_t len,
                                   uint64_t timestamp_us);
int32_t vb_sender_set_audio_target(VbSenderHandle *handle, uint8_t audio_target);
void vb_sender_set_control_callback(VbSenderHandle *handle, VbEncoderControlCallback on_control,
                                   void *user_data);
bool vb_sender_is_connected(VbSenderHandle *handle);
void vb_sender_stop(VbSenderHandle *handle);

VbWebShareHandle *vb_web_share_start(const char *host, uint16_t port, const char *pin);
char *vb_web_share_url(const VbWebShareHandle *handle);
bool vb_web_share_push_video(VbWebShareHandle *handle, const uint8_t *data_ptr, size_t len,
                             uint64_t timestamp_us, bool keyframe);
bool vb_web_share_push_audio(VbWebShareHandle *handle, const uint8_t *pcm_ptr, size_t len,
                             uint64_t timestamp_us);
void vb_web_share_stop(VbWebShareHandle *handle);

#ifdef __cplusplus
}
#endif

#endif
