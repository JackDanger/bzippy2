/* FFI shim for 7-Zip's BZip2 coder classes (external/7zip, CPP/7zip/Compress),
 * compiled by build.rs under the ffi-anchor feature. Measurement oracle for
 * the confidence audit only; never part of the shipped crate. The coder
 * objects are created once and reused (their internal buffers are reused
 * across Code() calls, as inside the 7zz binary itself); streams ride
 * 7-Zip's own CBufInStream / CBufPtrSeqOutStream helpers. MyInitGuid.h
 * materialises the IID definitions for this whole static library.
 */
#include "Common/MyInitGuid.h"
#include "Common/MyTypes.h"

#include "7zip/ICoder.h"
#include "7zip/Common/StreamObjects.h"
#include "7zip/Compress/BZip2Encoder.h"
#include "7zip/Compress/BZip2Decoder.h"

namespace {
    /* Created on first use; their internal buffers persist across Code()
     * calls (as inside the 7zz binary). The class-level methods are private:
     * everything goes through the COM interfaces, as 7-Zip's own callers. */
    CMyComPtr<ICompressCoder> g_enc;
    CMyComPtr<ICompressSetCoderProperties> g_enc_props;
    CMyComPtr<ICompressCoder> g_dec;
}

extern "C" {

/* Encode with 7-Zip's BZip2 CEncoder, blockSizeMult = level (1..9) as the
 * kDictionarySize prop in bytes (level * 100000). Returns 0 on success,
 * 1 if dst was too small, 2 on other failure. */
int z7_bzip2_encode(const uint8_t *src, size_t src_len, uint8_t *dst, size_t dst_cap,
                    size_t *dst_len, uint32_t blockSizeMult)
{
    if (!g_enc)
    {
        g_enc = new NCompress::NBZip2::CEncoder;
        if (g_enc->QueryInterface(IID_ICompressSetCoderProperties,
                (void **)&g_enc_props) != S_OK)
            return 2;
    }
    CBufInStream in;
    CBufPtrSeqOutStream out;
    in.Init(src, src_len);
    out.Init(dst, dst_cap);
    PROPID id = NCoderPropID::kDictionarySize;
    PROPVARIANT pv;
    pv.vt = VT_UI4;
    pv.ulVal = blockSizeMult * 100000;
    HRESULT hr = g_enc_props->SetCoderProperties(&id, &pv, 1);
    if (SUCCEEDED(hr))
        hr = g_enc->Code(&in, &out, NULL, NULL, NULL);
    int r = hr == E_FAIL ? 1 : SUCCEEDED(hr) ? 0 : 2;    if (SUCCEEDED(hr))
        *dst_len = out.GetPos();
    return r;
}

/* Decode a complete .bz2 stream (with BZh magic) with 7-Zip's CDecoder.
 * Returns 0 on success, 1 if dst was too small, 2 on other failure. */
int z7_bzip2_decode(const uint8_t *src, size_t src_len, uint8_t *dst, size_t dst_cap,
                    size_t *dst_len)
{
    if (!g_dec)
        g_dec = new NCompress::NBZip2::CDecoder;
    CBufInStream in;
    CBufPtrSeqOutStream out;
    in.Init(src, src_len);
    out.Init(dst, dst_cap);
    HRESULT hr = g_dec->Code(&in, &out, NULL, NULL, NULL);
    int r = hr == E_FAIL ? 1 : SUCCEEDED(hr) ? 0 : 2;
    if (SUCCEEDED(hr))
        *dst_len = out.GetPos();
    return r;
}

} /* extern "C" */
