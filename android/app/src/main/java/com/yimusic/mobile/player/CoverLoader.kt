package com.yimusic.mobile.player

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.media3.common.util.BitmapLoader
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.allowHardware
import coil3.toBitmap
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.SettableFuture
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

private const val SIDE = 720
private val VIDEO_THUMB = Regex("^(https://i\\.ytimg\\.com/vi/[\\w-]+/)[\\w-]+\\.jpg")

/** Endereços a tentar, do mais nítido ao original. Nem todo vídeo tem as versões grandes. */
fun coverCandidates(url: String): List<String> {
    val base = VIDEO_THUMB.find(url)?.groupValues?.get(1) ?: return listOf(url)
    return listOf("${base}maxresdefault.jpg", "${base}hq720.jpg", url).distinct()
}

/** Recorte (x, y, lado) do meio. Miniatura 4:3 do YouTube traz faixas pretas em cima e embaixo. */
fun coverCrop(width: Int, height: Int, video: Boolean): Triple<Int, Int, Int> {
    val letterboxed = video && width * 3 == height * 4
    val side = minOf(width, if (letterboxed) width * 9 / 16 else height)
    return Triple((width - side) / 2, (height - side) / 2, side)
}

/** Capa quadrada e nítida para a notificação e a tela de bloqueio. */
class CoverLoader(private val context: Context, private val scope: CoroutineScope) : BitmapLoader {
    override fun supportsMimeType(mimeType: String) = mimeType.startsWith("image/")

    override fun decodeBitmap(data: ByteArray): ListenableFuture<Bitmap> =
        BitmapFactory.decodeByteArray(data, 0, data.size)?.let { Futures.immediateFuture(it) }
            ?: Futures.immediateFailedFuture(IOException("Capa ilegível"))

    override fun loadBitmap(uri: Uri): ListenableFuture<Bitmap> {
        val result = SettableFuture.create<Bitmap>()
        val job = scope.launch(Dispatchers.Default) {
            try {
                result.set(load(uri.toString()))
            } catch (e: Exception) {
                result.setException(e)
            }
        }
        // Serviço encerrado no meio do caminho: ninguém fica esperando.
        job.invokeOnCompletion { if (it != null) result.cancel(false) }
        return result
    }

    private suspend fun load(url: String): Bitmap {
        val video = VIDEO_THUMB.containsMatchIn(url)
        for (candidate in coverCandidates(url)) {
            val request = ImageRequest.Builder(context).data(candidate).size(SIDE * 2, SIDE).allowHardware(false).build()
            val image = SingletonImageLoader.get(context).execute(request).image ?: continue
            val full = image.toBitmap()
            val (x, y, side) = coverCrop(full.width, full.height, video)
            return Bitmap.createBitmap(full, x, y, side, side)
        }
        throw IOException("Capa indisponível")
    }
}
