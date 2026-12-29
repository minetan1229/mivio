#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/display.h>
#include <libavutil/imgutils.h>
#include <libavutil/log.h>
#include <libavutil/pixdesc.h>
#include <libswscale/swscale.h>

typedef enum {
    MIVIO_OK = 0,
    MIVIO_ERR_INVALID_ARG = -1,
    MIVIO_ERR_ALLOC = -2,
    MIVIO_ERR_OPEN_INPUT = -3,
    MIVIO_ERR_FIND_STREAM = -4,
    MIVIO_ERR_NO_VIDEO = -5,
    MIVIO_ERR_NO_DECODER = -6,
    MIVIO_ERR_CODEC_PARAMS = -7,
    MIVIO_ERR_CODEC_OPEN = -8,
    MIVIO_ERR_READ_FAILED = -9,
    MIVIO_ERR_SWS_INIT = -10,
    MIVIO_ERR_FRAME_TOO_LARGE = -11,
    MIVIO_ERR_SEEK_FAILED = -12,
    MIVIO_ERR_PACKET_LIMIT = -13,
    MIVIO_ERR_CANCELLED = -99
} MivioStatus;

typedef struct {
    int64_t pts;
    int64_t dts;
    int64_t duration;
    int64_t pkt_pos;
    uint32_t pkt_size;
    uint8_t has_pts;
    uint8_t has_dts;
    uint8_t has_duration;
    uint8_t is_keyframe;
} MivioPacketMeta;

typedef struct {
    uint32_t width;
    uint32_t height;
    uint32_t sar_num;
    uint32_t sar_den;
    int32_t raw_sar_num;
    int32_t raw_sar_den;
    int32_t rotation_degrees;
    int32_t tb_num;
    int32_t tb_den;
    int32_t avg_fps_num;
    int32_t avg_fps_den;
    int32_t r_fps_num;
    int32_t r_fps_den;
    uint8_t is_hdr;
    char codec_name[64];
    char pixel_format[64];
} MivioStreamInfo;

typedef char mivio_stream_info_size_check[(sizeof(MivioStreamInfo) == 184) ? 1 : -1];

typedef struct {
    AVFormatContext *fmt_ctx;
    AVCodecContext *codec_ctx;
    int video_stream_index;
    struct SwsContext *sws_ctx;
    int sws_w;
    int sws_h;
    int sws_fmt;
    int sws_cs;
    int sws_range;
    int flushed;
    int32_t (*cancel_fn)(const void *);
    const void *cancel_ctx;
} MivioHandle;

typedef int32_t (*MivioCancelFn)(const void *cancel_ctx);
typedef void (*MivioProgressFn)(uint64_t scanned, double progress, void *user_data);
typedef int32_t (*MivioFrameFn)(
    int64_t pts,
    int32_t has_pts,
    uint32_t width,
    uint32_t height,
    uint8_t pict_type,
    const uint8_t *rgba,
    size_t rgba_len,
    void *user_data
);

static const size_t MIVIO_MAX_PACKETS = 5000000;

static int is_cancelled(const MivioHandle *h) {
    if (h != NULL && h->cancel_fn != NULL && h->cancel_fn(h->cancel_ctx) != 0) {
        return 1;
    }
    return 0;
}

static int interrupt_cb(void *opaque) {
    return is_cancelled((const MivioHandle *)opaque);
}

void mivio_ff_init(void) {
    av_log_set_level(AV_LOG_QUIET);
}

void mivio_ff_smoke_check(uint32_t out_versions[4]) {
    av_log_set_level(AV_LOG_QUIET);
    if (out_versions != NULL) {
        out_versions[0] = avformat_version();
        out_versions[1] = avcodec_version();
        out_versions[2] = avutil_version();
        out_versions[3] = swscale_version();
    }
}

static int32_t normalize_quadrant_degrees(int32_t deg) {
    deg = ((deg % 360) + 360) % 360;
    if (deg >= 45 && deg < 135) {
        return 90;
    }
    if (deg >= 135 && deg < 225) {
        return 180;
    }
    if (deg >= 225 && deg < 315) {
        return 270;
    }
    return 0;
}

static int32_t extract_rotation_degrees(const AVStream *stream) {
    const uint8_t *data = NULL;
    size_t size = 0;
#if LIBAVCODEC_VERSION_INT >= AV_VERSION_INT(60, 29, 100)
    const AVPacketSideData *sd = av_packet_side_data_get(
        stream->codecpar->coded_side_data,
        stream->codecpar->nb_coded_side_data,
        AV_PKT_DATA_DISPLAYMATRIX
    );
    if (sd != NULL) {
        data = sd->data;
        size = sd->size;
    }
#endif
#if LIBAVFORMAT_VERSION_MAJOR < 62
    if (data == NULL) {
        data = av_stream_get_side_data(stream, AV_PKT_DATA_DISPLAYMATRIX, &size);
    }
#endif
    if (data != NULL && size >= 9 * sizeof(int32_t)) {
        double theta = av_display_rotation_get((const int32_t *)data);
        if (!isnan(theta)) {
            return normalize_quadrant_degrees((int32_t)llround(theta));
        }
    }
    AVDictionaryEntry *tag = av_dict_get(stream->metadata, "rotate", NULL, 0);
    if (tag != NULL && tag->value != NULL) {
        return normalize_quadrant_degrees((int32_t)strtol(tag->value, NULL, 10));
    }
    return 0;
}

static uint8_t detect_is_hdr(const AVStream *stream) {
    if (stream == NULL || stream->codecpar == NULL) {
        return 0;
    }
    enum AVColorTransferCharacteristic trc = stream->codecpar->color_trc;
    if (trc == AVCOL_TRC_SMPTE2084 || trc == AVCOL_TRC_ARIB_STD_B67) {
        return 1;
    }
    return 0;
}

int32_t mivio_ff_open(const char *path, MivioHandle **out_handle, MivioStreamInfo *out_info) {
    if (path == NULL || out_handle == NULL || out_info == NULL) {
        return MIVIO_ERR_INVALID_ARG;
    }
    *out_handle = NULL;
    memset(out_info, 0, sizeof(*out_info));

    MivioHandle *h = (MivioHandle *)calloc(1, sizeof(MivioHandle));
    if (h == NULL) {
        return MIVIO_ERR_ALLOC;
    }
    h->video_stream_index = -1;
    h->sws_fmt = -1;
    h->sws_cs = -1;
    h->sws_range = -1;

    h->fmt_ctx = avformat_alloc_context();
    if (h->fmt_ctx == NULL) {
        free(h);
        return MIVIO_ERR_ALLOC;
    }
    h->fmt_ctx->interrupt_callback.callback = interrupt_cb;
    h->fmt_ctx->interrupt_callback.opaque = h;

    if (avformat_open_input(&h->fmt_ctx, path, NULL, NULL) < 0) {
        avformat_free_context(h->fmt_ctx);
        free(h);
        return MIVIO_ERR_OPEN_INPUT;
    }
    if (avformat_find_stream_info(h->fmt_ctx, NULL) < 0) {
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return MIVIO_ERR_FIND_STREAM;
    }

    int chosen = -1;
    for (unsigned int i = 0; i < h->fmt_ctx->nb_streams; i++) {
        AVStream *st = h->fmt_ctx->streams[i];
        if (st->codecpar->codec_type != AVMEDIA_TYPE_VIDEO) {
            continue;
        }
        if ((st->disposition & AV_DISPOSITION_ATTACHED_PIC) != 0) {
            continue;
        }
        chosen = (int)i;
        break;
    }

    if (chosen < 0) {
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return MIVIO_ERR_NO_VIDEO;
    }

    h->video_stream_index = chosen;
    AVStream *st = h->fmt_ctx->streams[chosen];
    const AVCodec *codec = avcodec_find_decoder(st->codecpar->codec_id);
    if (codec == NULL) {
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return MIVIO_ERR_NO_DECODER;
    }

    h->codec_ctx = avcodec_alloc_context3(codec);
    if (h->codec_ctx == NULL) {
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return MIVIO_ERR_ALLOC;
    }
    if (avcodec_parameters_to_context(h->codec_ctx, st->codecpar) < 0) {
        avcodec_free_context(&h->codec_ctx);
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return MIVIO_ERR_CODEC_PARAMS;
    }
    h->codec_ctx->thread_count = 1;
    if (avcodec_open2(h->codec_ctx, codec, NULL) < 0) {
        avcodec_free_context(&h->codec_ctx);
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return MIVIO_ERR_CODEC_OPEN;
    }

    out_info->width = (uint32_t)(h->codec_ctx->width > 0 ? h->codec_ctx->width : 0);
    out_info->height = (uint32_t)(h->codec_ctx->height > 0 ? h->codec_ctx->height : 0);

    AVRational sar = av_guess_sample_aspect_ratio(h->fmt_ctx, st, NULL);
    out_info->raw_sar_num = sar.num;
    out_info->raw_sar_den = sar.den;
    if (sar.num > 0 && sar.den > 0) {
        out_info->sar_num = (uint32_t)sar.num;
        out_info->sar_den = (uint32_t)sar.den;
    } else {
        out_info->sar_num = 1;
        out_info->sar_den = 1;
    }
    out_info->rotation_degrees = extract_rotation_degrees(st);
    out_info->tb_num = st->time_base.num;
    out_info->tb_den = st->time_base.den;
    out_info->avg_fps_num = st->avg_frame_rate.num;
    out_info->avg_fps_den = st->avg_frame_rate.den;
    out_info->r_fps_num = st->r_frame_rate.num;
    out_info->r_fps_den = st->r_frame_rate.den;
    out_info->is_hdr = detect_is_hdr(st);

    if (codec->name != NULL) {
        strncpy(out_info->codec_name, codec->name, sizeof(out_info->codec_name) - 1);
    }
    const char *pix_name = av_get_pix_fmt_name(h->codec_ctx->pix_fmt);
    if (pix_name != NULL) {
        strncpy(out_info->pixel_format, pix_name, sizeof(out_info->pixel_format) - 1);
    }

    *out_handle = h;
    return MIVIO_OK;
}

int32_t mivio_ff_scan_packets(
    MivioHandle *h,
    MivioCancelFn cancel_fn,
    const void *cancel_ctx,
    MivioProgressFn progress_fn,
    void *user_data,
    MivioPacketMeta **out_packets,
    size_t *out_count
) {
    if (h == NULL || out_packets == NULL || out_count == NULL) {
        return MIVIO_ERR_INVALID_ARG;
    }
    *out_packets = NULL;
    *out_count = 0;
    h->cancel_fn = cancel_fn;
    h->cancel_ctx = cancel_ctx;

    AVPacket *pkt = av_packet_alloc();
    if (pkt == NULL) {
        h->cancel_fn = NULL;
        h->cancel_ctx = NULL;
        return MIVIO_ERR_ALLOC;
    }

    int64_t file_size = -1;
    if (h->fmt_ctx->pb != NULL) {
        file_size = avio_size(h->fmt_ctx->pb);
    }

    size_t cap = 256;
    size_t len = 0;
    MivioPacketMeta *buf = (MivioPacketMeta *)malloc(cap * sizeof(MivioPacketMeta));
    if (buf == NULL) {
        av_packet_free(&pkt);
        h->cancel_fn = NULL;
        h->cancel_ctx = NULL;
        return MIVIO_ERR_ALLOC;
    }

    int32_t status = MIVIO_OK;
    while (1) {
        if (is_cancelled(h)) {
            status = MIVIO_ERR_CANCELLED;
            break;
        }
        int ret = av_read_frame(h->fmt_ctx, pkt);
        if (ret < 0) {
            if (is_cancelled(h)) {
                status = MIVIO_ERR_CANCELLED;
            } else if (ret != AVERROR_EOF) {
                status = MIVIO_ERR_READ_FAILED;
            }
            break;
        }
        if (pkt->stream_index == h->video_stream_index &&
            (pkt->flags & AV_PKT_FLAG_DISCARD) == 0) {
            if (len >= MIVIO_MAX_PACKETS) {
                av_packet_unref(pkt);
                status = MIVIO_ERR_PACKET_LIMIT;
                break;
            }
            if (len == cap) {
                if (cap > SIZE_MAX / 2 / sizeof(MivioPacketMeta)) {
                    av_packet_unref(pkt);
                    status = MIVIO_ERR_ALLOC;
                    break;
                }
                size_t new_cap = cap * 2;
                MivioPacketMeta *grown = (MivioPacketMeta *)realloc(buf, new_cap * sizeof(MivioPacketMeta));
                if (grown == NULL) {
                    av_packet_unref(pkt);
                    status = MIVIO_ERR_ALLOC;
                    break;
                }
                buf = grown;
                cap = new_cap;
            }
            MivioPacketMeta m;
            m.pts = pkt->pts;
            m.dts = pkt->dts;
            m.duration = pkt->duration;
            m.pkt_pos = pkt->pos;
            m.pkt_size = pkt->size > 0 ? (uint32_t)pkt->size : 0;
            m.has_pts = pkt->pts != AV_NOPTS_VALUE ? 1 : 0;
            m.has_dts = pkt->dts != AV_NOPTS_VALUE ? 1 : 0;
            m.has_duration = pkt->duration > 0 ? 1 : 0;
            m.is_keyframe = (pkt->flags & AV_PKT_FLAG_KEY) != 0 ? 1 : 0;
            buf[len++] = m;

            if (progress_fn != NULL && (len % 256 == 0)) {
                double prog = -1.0;
                if (file_size > 0 && pkt->pos >= 0) {
                    prog = (double)pkt->pos / (double)file_size;
                    if (prog > 1.0) {
                        prog = 1.0;
                    }
                }
                progress_fn((uint64_t)len, prog, user_data);
            }
        }
        av_packet_unref(pkt);
    }

    av_packet_free(&pkt);
    h->cancel_fn = NULL;
    h->cancel_ctx = NULL;

    if (status != MIVIO_OK) {
        free(buf);
        return status;
    }

    *out_packets = buf;
    *out_count = len;
    return MIVIO_OK;
}

void mivio_ff_free_packets(MivioPacketMeta *packets) {
    free(packets);
}

static int resolve_sws_colorspace(int cs, int height) {
    switch (cs) {
        case AVCOL_SPC_BT709:
            return SWS_CS_ITU709;
        case AVCOL_SPC_BT470BG:
        case AVCOL_SPC_SMPTE170M:
            return SWS_CS_ITU601;
        case AVCOL_SPC_SMPTE240M:
            return SWS_CS_SMPTE240M;
        case AVCOL_SPC_BT2020_NCL:
        case AVCOL_SPC_BT2020_CL:
            return SWS_CS_BT2020;
        default:
            return height >= 720 ? SWS_CS_ITU709 : SWS_CS_ITU601;
    }
}

static uint8_t map_pict_type(enum AVPictureType pt) {
    switch (pt) {
        case AV_PICTURE_TYPE_I:
            return 1;
        case AV_PICTURE_TYPE_P:
            return 2;
        case AV_PICTURE_TYPE_B:
            return 3;
        default:
            return 0;
    }
}

typedef enum {
    MIVIO_SEEK_KEYFRAME = 0,
    MIVIO_SEEK_FILE = 1,
    MIVIO_SEEK_BYTE_START = 2
} MivioSeekMode;

static const int MIVIO_MAX_FRAME_DIM = 16384;
static const size_t MIVIO_MAX_FRAME_PIXELS = (size_t)256 * 1024 * 1024;

static int32_t emit_converted_frame(
    MivioHandle *h,
    AVFrame *frame,
    MivioFrameFn frame_fn,
    void *user_data
) {
    int w = frame->width;
    int h_px = frame->height;
    int fmt = frame->format;
    if (w <= 0 || h_px <= 0) {
        return MIVIO_OK;
    }
    if (w > MIVIO_MAX_FRAME_DIM || h_px > MIVIO_MAX_FRAME_DIM ||
        (size_t)w * (size_t)h_px > MIVIO_MAX_FRAME_PIXELS) {
        return MIVIO_ERR_FRAME_TOO_LARGE;
    }
    int cs = resolve_sws_colorspace(frame->colorspace, h_px);
    int src_range = frame->color_range == AVCOL_RANGE_JPEG ? 1 : 0;

    if (h->sws_ctx == NULL || h->sws_w != w || h->sws_h != h_px || h->sws_fmt != fmt ||
        h->sws_cs != cs || h->sws_range != src_range) {
        if (h->sws_ctx != NULL) {
            sws_freeContext(h->sws_ctx);
        }
        h->sws_ctx = sws_getContext(
            w, h_px, (enum AVPixelFormat)fmt,
            w, h_px, AV_PIX_FMT_RGBA,
            SWS_BILINEAR | SWS_ACCURATE_RND,
            NULL, NULL, NULL
        );
        if (h->sws_ctx == NULL) {
            return MIVIO_ERR_SWS_INIT;
        }
        const int *inv_table = sws_getCoefficients(cs);
        const int *table = sws_getCoefficients(SWS_CS_DEFAULT);
        sws_setColorspaceDetails(h->sws_ctx, inv_table, src_range, table, 1, 0, 1 << 16, 1 << 16);
        h->sws_w = w;
        h->sws_h = h_px;
        h->sws_fmt = fmt;
        h->sws_cs = cs;
        h->sws_range = src_range;
    }

    uint8_t *dst_data[4] = {NULL, NULL, NULL, NULL};
    int dst_linesize[4] = {0, 0, 0, 0};
    if (av_image_alloc(dst_data, dst_linesize, w, h_px, AV_PIX_FMT_RGBA, 16) < 0) {
        return MIVIO_ERR_ALLOC;
    }

    sws_scale(
        h->sws_ctx,
        (const uint8_t *const *)frame->data,
        frame->linesize,
        0,
        h_px,
        dst_data,
        dst_linesize
    );

    size_t row_bytes = (size_t)w * 4;
    size_t total_bytes = row_bytes * (size_t)h_px;
    int64_t best_pts = frame->best_effort_timestamp;
    int32_t has_pts = best_pts != AV_NOPTS_VALUE ? 1 : 0;
    int32_t cb_ret;
    if ((size_t)dst_linesize[0] == row_bytes) {
        cb_ret = frame_fn(
            best_pts,
            has_pts,
            (uint32_t)w,
            (uint32_t)h_px,
            map_pict_type(frame->pict_type),
            dst_data[0],
            total_bytes,
            user_data
        );
        av_freep(&dst_data[0]);
        return cb_ret;
    }

    uint8_t *packed = (uint8_t *)malloc(total_bytes);
    if (packed == NULL) {
        av_freep(&dst_data[0]);
        return MIVIO_ERR_ALLOC;
    }
    for (int y = 0; y < h_px; y++) {
        memcpy(packed + (size_t)y * row_bytes, dst_data[0] + (size_t)y * (size_t)dst_linesize[0], row_bytes);
    }
    av_freep(&dst_data[0]);

    cb_ret = frame_fn(
        best_pts,
        has_pts,
        (uint32_t)w,
        (uint32_t)h_px,
        map_pict_type(frame->pict_type),
        packed,
        total_bytes,
        user_data
    );
    free(packed);
    return cb_ret;
}

static int32_t drain_available_frames(
    MivioHandle *h,
    AVFrame *frame,
    MivioFrameFn frame_fn,
    void *user_data,
    int *out_stop
) {
    while (!(*out_stop)) {
        if (is_cancelled(h)) {
            return MIVIO_ERR_CANCELLED;
        }
        int r = avcodec_receive_frame(h->codec_ctx, frame);
        if (r == AVERROR(EAGAIN) || r == AVERROR_EOF) {
            return MIVIO_OK;
        }
        if (r < 0) {
            return MIVIO_OK;
        }
        int32_t cb = emit_converted_frame(h, frame, frame_fn, user_data);
        av_frame_unref(frame);
        if (cb != 0) {
            *out_stop = 1;
            if (cb < 0) {
                return cb;
            }
        }
    }
    return MIVIO_OK;
}

static int32_t decode_loop(
    MivioHandle *h,
    MivioFrameFn frame_fn,
    void *user_data,
    int32_t *out_eof
) {
    if (out_eof != NULL) {
        *out_eof = 0;
    }

    AVPacket *pkt = av_packet_alloc();
    AVFrame *frame = av_frame_alloc();
    if (pkt == NULL || frame == NULL) {
        av_packet_free(&pkt);
        av_frame_free(&frame);
        return MIVIO_ERR_ALLOC;
    }

    int32_t status = MIVIO_OK;
    int stop = 0;
    int hit_eof = 0;

    status = drain_available_frames(h, frame, frame_fn, user_data, &stop);
    if (h->flushed) {
        if (status == MIVIO_OK && !stop && out_eof != NULL) {
            *out_eof = 1;
        }
        av_packet_free(&pkt);
        av_frame_free(&frame);
        return status;
    }

    while (status == MIVIO_OK && !stop) {
        if (is_cancelled(h)) {
            status = MIVIO_ERR_CANCELLED;
            break;
        }
        int ret = av_read_frame(h->fmt_ctx, pkt);
        if (ret < 0) {
            if (is_cancelled(h)) {
                status = MIVIO_ERR_CANCELLED;
            } else if (ret == AVERROR_EOF) {
                hit_eof = 1;
            } else {
                status = MIVIO_ERR_READ_FAILED;
            }
            break;
        }
        if (pkt->stream_index == h->video_stream_index &&
            (pkt->flags & AV_PKT_FLAG_DISCARD) == 0) {
            while (status == MIVIO_OK && !stop) {
                int sret = avcodec_send_packet(h->codec_ctx, pkt);
                if (sret == AVERROR(EAGAIN)) {
                    status = drain_available_frames(h, frame, frame_fn, user_data, &stop);
                    continue;
                }
                if (sret >= 0) {
                    status = drain_available_frames(h, frame, frame_fn, user_data, &stop);
                }
                break;
            }
        }
        av_packet_unref(pkt);
    }

    if (status == MIVIO_OK && !stop && hit_eof) {
        h->flushed = 1;
        (void)avcodec_send_packet(h->codec_ctx, NULL);
        status = drain_available_frames(h, frame, frame_fn, user_data, &stop);
        if (status == MIVIO_OK && !stop && out_eof != NULL) {
            *out_eof = 1;
        }
    }

    av_packet_free(&pkt);
    av_frame_free(&frame);
    return status;
}

int32_t mivio_ff_decode_from_seek(
    MivioHandle *h,
    int64_t seek_pts,
    int32_t seek_to_start,
    MivioCancelFn cancel_fn,
    const void *cancel_ctx,
    MivioFrameFn frame_fn,
    void *user_data,
    int32_t *out_eof
) {
    if (h == NULL || frame_fn == NULL) {
        return MIVIO_ERR_INVALID_ARG;
    }
    h->cancel_fn = cancel_fn;
    h->cancel_ctx = cancel_ctx;

    int seek_ret;
    if (seek_to_start == MIVIO_SEEK_BYTE_START) {
        seek_ret = av_seek_frame(h->fmt_ctx, -1, 0, AVSEEK_FLAG_BYTE);
    } else if (seek_to_start == MIVIO_SEEK_FILE) {
        seek_ret = avformat_seek_file(h->fmt_ctx, h->video_stream_index, INT64_MIN, seek_pts, seek_pts, AVSEEK_FLAG_BACKWARD);
    } else {
        seek_ret = av_seek_frame(h->fmt_ctx, h->video_stream_index, seek_pts, AVSEEK_FLAG_BACKWARD);
    }
    if (seek_ret < 0) {
        seek_ret = av_seek_frame(h->fmt_ctx, h->video_stream_index, seek_pts, AVSEEK_FLAG_BACKWARD);
        if (seek_ret < 0 && seek_to_start == MIVIO_SEEK_BYTE_START) {
            h->cancel_fn = NULL;
            h->cancel_ctx = NULL;
            return MIVIO_ERR_SEEK_FAILED;
        }
    }
    avcodec_flush_buffers(h->codec_ctx);
    h->flushed = 0;

    int32_t status = decode_loop(h, frame_fn, user_data, out_eof);
    h->cancel_fn = NULL;
    h->cancel_ctx = NULL;
    return status;
}

int32_t mivio_ff_decode_continue(
    MivioHandle *h,
    MivioCancelFn cancel_fn,
    const void *cancel_ctx,
    MivioFrameFn frame_fn,
    void *user_data,
    int32_t *out_eof
) {
    if (h == NULL || frame_fn == NULL) {
        return MIVIO_ERR_INVALID_ARG;
    }
    h->cancel_fn = cancel_fn;
    h->cancel_ctx = cancel_ctx;
    int32_t status = decode_loop(h, frame_fn, user_data, out_eof);
    h->cancel_fn = NULL;
    h->cancel_ctx = NULL;
    return status;
}

void mivio_ff_close(MivioHandle *h) {
    if (h == NULL) {
        return;
    }
    if (h->sws_ctx != NULL) {
        sws_freeContext(h->sws_ctx);
    }
    if (h->codec_ctx != NULL) {
        avcodec_free_context(&h->codec_ctx);
    }
    if (h->fmt_ctx != NULL) {
        avformat_close_input(&h->fmt_ctx);
    }
    free(h);
}
