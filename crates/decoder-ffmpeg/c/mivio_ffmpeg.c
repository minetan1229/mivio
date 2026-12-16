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
    int32_t rotation_degrees;
    int32_t tb_num;
    int32_t tb_den;
    int32_t avg_fps_num;
    int32_t avg_fps_den;
    int32_t r_fps_num;
    int32_t r_fps_den;
    char codec_name[64];
    char pixel_format[64];
} MivioStreamInfo;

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

int32_t mivio_ff_open(const char *path, MivioHandle **out_handle, MivioStreamInfo *out_info) {
    if (path == NULL || out_handle == NULL || out_info == NULL) {
        return -1;
    }
    *out_handle = NULL;
    memset(out_info, 0, sizeof(*out_info));

    MivioHandle *h = (MivioHandle *)calloc(1, sizeof(MivioHandle));
    if (h == NULL) {
        return -2;
    }
    h->video_stream_index = -1;
    h->sws_fmt = -1;
    h->sws_cs = -1;
    h->sws_range = -1;

    h->fmt_ctx = avformat_alloc_context();
    if (h->fmt_ctx == NULL) {
        free(h);
        return -2;
    }
    h->fmt_ctx->interrupt_callback.callback = interrupt_cb;
    h->fmt_ctx->interrupt_callback.opaque = h;

    if (avformat_open_input(&h->fmt_ctx, path, NULL, NULL) < 0) {
        avformat_free_context(h->fmt_ctx);
        free(h);
        return -3;
    }
    if (avformat_find_stream_info(h->fmt_ctx, NULL) < 0) {
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return -4;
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
        return -5;
    }

    h->video_stream_index = chosen;
    AVStream *st = h->fmt_ctx->streams[chosen];
    const AVCodec *codec = avcodec_find_decoder(st->codecpar->codec_id);
    if (codec == NULL) {
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return -6;
    }

    h->codec_ctx = avcodec_alloc_context3(codec);
    if (h->codec_ctx == NULL) {
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return -2;
    }
    if (avcodec_parameters_to_context(h->codec_ctx, st->codecpar) < 0) {
        avcodec_free_context(&h->codec_ctx);
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return -7;
    }
    h->codec_ctx->thread_count = 1;
    if (avcodec_open2(h->codec_ctx, codec, NULL) < 0) {
        avcodec_free_context(&h->codec_ctx);
        avformat_close_input(&h->fmt_ctx);
        free(h);
        return -8;
    }

    out_info->width = (uint32_t)(h->codec_ctx->width > 0 ? h->codec_ctx->width : 0);
    out_info->height = (uint32_t)(h->codec_ctx->height > 0 ? h->codec_ctx->height : 0);

    AVRational sar = av_guess_sample_aspect_ratio(h->fmt_ctx, st, NULL);
    out_info->sar_num = (uint32_t)(sar.num > 0 ? sar.num : 1);
    out_info->sar_den = (uint32_t)(sar.den > 0 ? sar.den : 1);
    out_info->rotation_degrees = extract_rotation_degrees(st);
    out_info->tb_num = st->time_base.num;
    out_info->tb_den = st->time_base.den;
    out_info->avg_fps_num = st->avg_frame_rate.num;
    out_info->avg_fps_den = st->avg_frame_rate.den;
    out_info->r_fps_num = st->r_frame_rate.num;
    out_info->r_fps_den = st->r_frame_rate.den;

    if (codec->name != NULL) {
        strncpy(out_info->codec_name, codec->name, sizeof(out_info->codec_name) - 1);
    }
    const char *pix_name = av_get_pix_fmt_name(h->codec_ctx->pix_fmt);
    if (pix_name != NULL) {
        strncpy(out_info->pixel_format, pix_name, sizeof(out_info->pixel_format) - 1);
    }

    *out_handle = h;
    return 0;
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
        return -1;
    }
    *out_packets = NULL;
    *out_count = 0;
    h->cancel_fn = cancel_fn;
    h->cancel_ctx = cancel_ctx;

    AVPacket *pkt = av_packet_alloc();
    if (pkt == NULL) {
        h->cancel_fn = NULL;
    h->cancel_ctx = NULL;
        return -2;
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
        return -2;
    }

    int32_t status = 0;
    while (1) {
        if (is_cancelled(h)) {
            status = -99;
            break;
        }
        int ret = av_read_frame(h->fmt_ctx, pkt);
        if (ret < 0) {
            if (is_cancelled(h)) {
                status = -99;
            } else if (ret != AVERROR_EOF) {
                status = -9;
            }
            break;
        }
        if (pkt->stream_index == h->video_stream_index) {
            if (len == cap) {
                if (cap > SIZE_MAX / 2 / sizeof(MivioPacketMeta)) {
                    av_packet_unref(pkt);
                    status = -2;
                    break;
                }
                size_t new_cap = cap * 2;
                MivioPacketMeta *grown = (MivioPacketMeta *)realloc(buf, new_cap * sizeof(MivioPacketMeta));
                if (grown == NULL) {
                    av_packet_unref(pkt);
                    status = -2;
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

    if (status != 0) {
        free(buf);
        return status;
    }

    *out_packets = buf;
    *out_count = len;
    return 0;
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
        return 0;
    }
    if (w > MIVIO_MAX_FRAME_DIM || h_px > MIVIO_MAX_FRAME_DIM ||
        (size_t)w * (size_t)h_px > MIVIO_MAX_FRAME_PIXELS) {
        return -11;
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
            return -10;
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
        return -2;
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
        return -2;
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

int32_t mivio_ff_decode_from_seek(
    MivioHandle *h,
    int64_t seek_pts,
    int32_t seek_to_start,
    MivioCancelFn cancel_fn,
    const void *cancel_ctx,
    MivioFrameFn frame_fn,
    void *user_data
) {
    if (h == NULL || frame_fn == NULL) {
        return -1;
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
            return -12;
        }
    }
    avcodec_flush_buffers(h->codec_ctx);

    AVPacket *pkt = av_packet_alloc();
    AVFrame *frame = av_frame_alloc();
    if (pkt == NULL || frame == NULL) {
        av_packet_free(&pkt);
        av_frame_free(&frame);
        h->cancel_fn = NULL;
    h->cancel_ctx = NULL;
        return -2;
    }

    int32_t status = 0;
    int stop = 0;

    while (!stop) {
        if (is_cancelled(h)) {
            status = -99;
            break;
        }
        int ret = av_read_frame(h->fmt_ctx, pkt);
        if (ret < 0) {
            if (is_cancelled(h)) {
                status = -99;
            }
            break;
        }
        if (pkt->stream_index == h->video_stream_index) {
            if (avcodec_send_packet(h->codec_ctx, pkt) >= 0) {
                while (!stop) {
                    int r = avcodec_receive_frame(h->codec_ctx, frame);
                    if (r == AVERROR(EAGAIN) || r == AVERROR_EOF) {
                        break;
                    }
                    if (r < 0) {
                        break;
                    }
                    int32_t cb = emit_converted_frame(h, frame, frame_fn, user_data);
                    av_frame_unref(frame);
                    if (cb != 0) {
                        if (cb < 0) {
                            status = cb;
                        }
                        stop = 1;
                    }
                }
            }
        }
        av_packet_unref(pkt);
    }

    if (status == 0 && !stop) {
        avcodec_send_packet(h->codec_ctx, NULL);
        while (!stop) {
            if (is_cancelled(h)) {
                status = -99;
                break;
            }
            int r = avcodec_receive_frame(h->codec_ctx, frame);
            if (r == AVERROR(EAGAIN) || r == AVERROR_EOF || r < 0) {
                break;
            }
            int32_t cb = emit_converted_frame(h, frame, frame_fn, user_data);
            av_frame_unref(frame);
            if (cb != 0) {
                if (cb < 0) {
                    status = cb;
                }
                stop = 1;
            }
        }
    }

    av_packet_free(&pkt);
    av_frame_free(&frame);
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
