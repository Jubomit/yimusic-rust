package com.yimusic.mobile.ui

import android.content.Context
import android.util.LruCache
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.produceState
import androidx.compose.ui.platform.LocalContext
import androidx.core.graphics.scale
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.allowHardware
import coil3.toBitmap
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Cor dominante de uma capa: matiz em graus e força de 0 (cinza) a 1. */
data class Seed(val hue: Float, val chroma: Float)

/** Sem capa: o vinho da marca. */
val BRAND_SEED = Seed(350f, 0.5f)

private const val BINS = 24
private const val MAX_CHROMA = 0.7f

/** Escolhe o matiz que mais aparece, ignorando o que é quase preto, branco ou cinza. */
fun seedOf(pixels: IntArray): Seed {
    if (pixels.isEmpty()) return BRAND_SEED
    val weight = FloatArray(BINS)
    val x = FloatArray(BINS)
    val y = FloatArray(BINS)
    val saturation = FloatArray(BINS)
    for (pixel in pixels) {
        val r = (pixel shr 16 and 0xFF) / 255f
        val g = (pixel shr 8 and 0xFF) / 255f
        val b = (pixel and 0xFF) / 255f
        val max = maxOf(r, g, b)
        val range = max - minOf(r, g, b)
        if (range < 0.08f) continue
        val sector = when (max) {
            r -> ((g - b) / range + 6) % 6
            g -> (b - r) / range + 2
            else -> (r - g) / range + 4
        }
        val hue = sector * 60
        val bin = (hue / 360 * BINS).toInt().coerceIn(0, BINS - 1)
        val angle = Math.toRadians(hue.toDouble())
        weight[bin] += range
        x[bin] += range * cos(angle).toFloat()
        y[bin] += range * sin(angle).toFloat()
        saturation[bin] += range * range / max
    }
    // Uma cor na divisa de duas faixas não perde para outra menor.
    fun near(i: Int, of: FloatArray) = of[(i + BINS - 1) % BINS] + of[i] + of[(i + 1) % BINS]
    val best = weight.indices.maxBy { near(it, weight) }
    val total = near(best, weight)
    // Capa em preto e branco: o app também fica quase neutro.
    if (total / pixels.size < 0.02f) return Seed(BRAND_SEED.hue, 0.04f)
    val hue = Math.toDegrees(atan2(near(best, y), near(best, x)).toDouble()).toFloat()
    return Seed((hue + 360) % 360, (near(best, saturation) / total).coerceIn(0.15f, MAX_CHROMA))
}

private val seeds = LruCache<String, Seed>(300)

/** Cor da capa em `url`; `null` enquanto não se sabe. Ao trocar de capa, guarda a anterior até a nova chegar. */
@Composable
fun rememberSeed(url: String?): Seed? {
    val context = LocalContext.current
    return produceState(url?.let { seeds.get(it) }, url) {
        value = url?.takeIf { it.isNotEmpty() }?.let { seeds.get(it) ?: readSeed(context, it) }
    }.value
}

private suspend fun readSeed(context: Context, url: String): Seed? = withContext(Dispatchers.Default) {
    val request = ImageRequest.Builder(context).data(url).size(64).allowHardware(false).build()
    val image = SingletonImageLoader.get(context).execute(request).image ?: return@withContext null
    val small = image.toBitmap().scale(32, 32)
    val pixels = IntArray(32 * 32)
    small.getPixels(pixels, 0, 32, 0, 0, 32, 32)
    seedOf(pixels).also { seeds.put(url, it) }
}
