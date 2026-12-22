package com.yimusic.mobile.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.crossfade
import com.yimusic.mobile.core.Card
import com.yimusic.mobile.player.Track

fun formatTime(ms: Long): String {
    val total = (ms / 1000).coerceAtLeast(0)
    val minutes = total / 60
    val seconds = (total % 60).toString().padStart(2, '0')
    return if (minutes >= 60) "${minutes / 60}:${(minutes % 60).toString().padStart(2, '0')}:$seconds" else "$minutes:$seconds"
}

/** Imagem que ocupa o espaço dado, com uma nota no lugar enquanto não chega. */
@Composable
fun Art(url: String?, modifier: Modifier = Modifier) {
    Box(modifier.background(Yi.colors.lift), contentAlignment = Alignment.Center) {
        Icon(YiIcons.Note, null, tint = Yi.colors.soft)
        if (!url.isNullOrEmpty()) {
            val context = LocalContext.current
            val request = remember(url, context) { ImageRequest.Builder(context).data(url).crossfade(Motion.ENTER).build() }
            AsyncImage(request, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        }
    }
}

@Composable
fun Cover(url: String?, size: Dp, modifier: Modifier = Modifier, round: Boolean = false, corner: Dp = 10.dp) {
    Art(url, modifier.size(size).clip(if (round) CircleShape else RoundedCornerShape(corner)))
}

/** Some aos poucos até o fundo; cada par é altura (0 a 1) e opacidade. */
fun Modifier.dissolveBottom(vararg stops: Pair<Float, Float>): Modifier {
    val fade = Brush.verticalGradient(*stops.map { (at, alpha) -> at to Color.Black.copy(alpha = alpha) }.toTypedArray())
    return graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
        drawContent()
        drawRect(fade, blendMode = BlendMode.DstIn)
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TrackRow(track: Track, onClick: () -> Unit, onMenu: () -> Unit, modifier: Modifier = Modifier, active: Boolean = false) {
    Row(
        modifier
            .fillMaxWidth()
            .combinedClickable(onClick = onClick, onLongClick = onMenu)
            .padding(start = 20.dp, top = 8.dp, bottom = 8.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(track.artworkUrl, 52.dp)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            Text(
                track.title,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleMedium,
                color = if (active) Yi.colors.pop else Yi.colors.ink,
                fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
            )
            Text(
                track.artist,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodySmall,
                color = Yi.colors.dim,
            )
        }
        if (track.durationMs > 0) {
            Text(formatTime(track.durationMs), style = MaterialTheme.typography.bodySmall.steady, color = Yi.colors.dim)
        }
        IconButton(onClick = onMenu) { Icon(YiIcons.More, "Opções de ${track.title}", tint = Yi.colors.dim) }
    }
}

@Composable
fun CardTile(card: Card, onClick: () -> Unit) {
    val round = card.kind == "artist"
    val side = if (round) 112.dp else 148.dp
    Column(
        Modifier.width(side).clip(RoundedCornerShape(18.dp)).clickable(onClick = onClick),
        horizontalAlignment = if (round) Alignment.CenterHorizontally else Alignment.Start,
    ) {
        Cover(card.cover, side, round = round, corner = 18.dp)
        Spacer(Modifier.height(8.dp))
        val align = if (round) TextAlign.Center else TextAlign.Start
        Text(card.title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium, textAlign = align)
        if (!round && card.subtitle.isNotEmpty()) {
            Text(card.subtitle, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = Yi.colors.dim)
        }
    }
}

/** Cartão alto, pintado com a cor da própria capa. */
@Composable
fun Poster(card: Card, onClick: () -> Unit) {
    val look = if (Yi.colors.light) Look.LIGHT else Look.DARK
    val own = rememberSeed(card.cover)?.let { paletteOf(it, look) }
    val back by animateColorAsState(own?.lift ?: Yi.colors.slab, tween(Motion.ENTER), label = "cartaz")
    Column(Modifier.width(216.dp).height(308.dp).clip(RoundedCornerShape(22.dp)).background(back).clickable(onClick = onClick)) {
        Art(card.cover, Modifier.fillMaxWidth().height(216.dp))
        Column(Modifier.padding(horizontal = 16.dp, vertical = 10.dp)) {
            Text(card.title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleLarge)
            Text(card.subtitle, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = own?.soft ?: Yi.colors.soft)
        }
    }
}

@Composable
fun SectionTitle(text: String, first: Boolean = false) {
    Text(
        text,
        Modifier.padding(start = 20.dp, end = 20.dp, top = if (first) 4.dp else 32.dp, bottom = 12.dp),
        style = MaterialTheme.typography.headlineSmall,
    )
}

/** Escurece (ou clareia) o alto da tela, para a hora e a bateria seguirem legíveis sobre as capas. */
@Composable
fun StatusScrim() {
    val ground = Yi.colors.ground
    val height = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 12.dp
    Box(Modifier.fillMaxWidth().height(height).background(Brush.verticalGradient(0f to ground.copy(alpha = 0.85f), 0.6f to ground.copy(alpha = 0.6f), 1f to ground.copy(alpha = 0f))))
}

/** Linha de uma ação só: menu, busca recente, ajuste. */
@Composable
fun LineItem(text: String, icon: ImageVector? = null, detail: String? = null, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).heightIn(min = 56.dp).padding(horizontal = 20.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, tint = Yi.colors.dim)
        Text(text, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (detail != null) Text(detail, style = MaterialTheme.typography.bodySmall, color = Yi.colors.dim)
    }
}

/** Barra grossa que se enche até o dedo, sem bolinha. Tocar pula, arrastar acompanha. */
@Composable
fun BarSlider(value: Float, onChange: (Float) -> Unit, modifier: Modifier = Modifier, onDone: () -> Unit = {}) {
    val pop = Yi.colors.pop
    val lift = Yi.colors.lift
    val change by rememberUpdatedState(onChange)
    val done by rememberUpdatedState(onDone)
    Box(
        modifier
            .fillMaxWidth()
            .height(48.dp)
            .semantics {
                progressBarRangeInfo = ProgressBarRangeInfo(value, 0f..1f)
                setProgress {
                    change(it.coerceIn(0f, 1f))
                    done()
                    true
                }
            }
            .pointerInput(Unit) {
                detectTapGestures {
                    change((it.x / size.width).coerceIn(0f, 1f))
                    done()
                }
            }
            .pointerInput(Unit) {
                detectHorizontalDragGestures(onDragEnd = { done() }, onDragCancel = { done() }) { touch, _ ->
                    touch.consume()
                    change((touch.position.x / size.width).coerceIn(0f, 1f))
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.fillMaxWidth().height(14.dp).clip(CircleShape)) {
            drawRect(lift)
            drawRect(pop, size = size.copy(width = size.width * value.coerceIn(0f, 1f)))
        }
    }
}

@Composable
fun Centered(text: String, action: String? = null, onAction: () -> Unit = {}) {
    Column(
        Modifier.fillMaxSize().padding(start = 32.dp, end = 32.dp, bottom = LocalBottomSpace.current),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(text, textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)
        if (action != null) {
            Spacer(Modifier.height(12.dp))
            Button(onClick = onAction, Modifier.height(52.dp)) { Text(action) }
        }
    }
}

/** Esqueleto enquanto carrega, erro com nova tentativa, ou o conteúdo; um dissolve no outro. */
@Composable
fun <T> Loaded(
    state: Load<T>,
    retry: () -> Unit,
    skeleton: @Composable () -> Unit = { ListSkeleton() },
    content: @Composable (T) -> Unit,
) {
    AnimatedContent(
        state,
        Modifier.fillMaxSize(),
        transitionSpec = { fadeIn(tween(Motion.ENTER)) togetherWith fadeOut(Motion.fade()) using null },
        // Dados novos na mesma tela não animam.
        contentKey = {
            when (it) {
                Load.Idle, Load.Loading -> 0
                is Load.Error -> 1
                is Load.Ready -> 2
            }
        },
        label = "carregar",
    ) { shown ->
        when (shown) {
            Load.Idle, Load.Loading -> Skeleton(skeleton)
            is Load.Error -> Centered(shown.message, "Tentar de novo", retry)
            is Load.Ready -> content(shown.value)
        }
    }
}

/** Pulsa o desenho inteiro de uma vez e o anuncia como um só item. */
@Composable
private fun Skeleton(content: @Composable () -> Unit) {
    val pulse = rememberInfiniteTransition(label = "esqueleto")
        .animateFloat(1f, 0.45f, infiniteRepeatable(tween(800), RepeatMode.Reverse), label = "pulso")
    Box(
        Modifier
            .fillMaxSize()
            .clipToBounds()
            .graphicsLayer { alpha = pulse.value }
            .clearAndSetSemantics {
                contentDescription = "Carregando"
                progressBarRangeInfo = ProgressBarRangeInfo.Indeterminate
            },
    ) { content() }
}

@Composable
private fun Bone(modifier: Modifier, shape: Shape = RoundedCornerShape(8.dp)) {
    Box(modifier.background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.12f), shape))
}

/** Linhas com as medidas de `TrackRow`, para nada pular quando o conteúdo entra. */
@Composable
fun ListSkeleton() {
    // A coluna passa do fim da tela de propósito; o que sobra é cortado.
    Column(Modifier.fillMaxWidth().wrapContentHeight(Alignment.Top, unbounded = true)) {
        repeat(12) { i ->
            Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Bone(Modifier.size(52.dp))
                Column(Modifier.weight(1f).padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Bone(Modifier.fillMaxWidth(if (i % 2 == 0) 0.7f else 0.55f).height(14.dp))
                    Bone(Modifier.fillMaxWidth(0.35f).height(10.dp))
                }
            }
        }
    }
}

/** Capa de borda a borda no alto, como em playlist e artista. */
@Composable
fun DetailSkeleton() {
    Column(Modifier.fillMaxWidth().wrapContentHeight(Alignment.Top, unbounded = true)) {
        Bone(Modifier.fillMaxWidth().height(380.dp).dissolveBottom(0.34f to 1f, 0.92f to 0f), RectangleShape)
        Spacer(Modifier.height(24.dp))
        ListSkeleton()
    }
}

@Composable
fun LyricsSkeleton() {
    Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(24.dp)) {
        listOf(0.8f, 0.6f, 0.9f, 0.5f, 0.75f, 0.65f, 0.85f).forEach { Bone(Modifier.fillMaxWidth(it).height(22.dp)) }
    }
}
