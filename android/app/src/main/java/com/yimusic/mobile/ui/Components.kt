package com.yimusic.mobile.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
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

@Composable
fun Cover(url: String?, size: Dp, modifier: Modifier = Modifier, round: Boolean = false) {
    val shape = if (round) CircleShape else RoundedCornerShape(8.dp)
    Box(
        modifier.size(size).clip(shape).background(MaterialTheme.colorScheme.surfaceVariant),
        contentAlignment = Alignment.Center,
    ) {
        Icon(Icons.Filled.MusicNote, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        if (!url.isNullOrEmpty()) {
            val context = LocalContext.current
            val request = remember(url, context) { ImageRequest.Builder(context).data(url).crossfade(Motion.ENTER).build() }
            AsyncImage(request, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TrackRow(track: Track, onClick: () -> Unit, onMenu: () -> Unit, modifier: Modifier = Modifier, active: Boolean = false) {
    Row(
        modifier
            .fillMaxWidth()
            .combinedClickable(onClick = onClick, onLongClick = onMenu)
            .padding(start = 16.dp, top = 6.dp, bottom = 6.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(track.artworkUrl, 52.dp)
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(
                track.title,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                color = if (active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
            )
            Text(
                listOf(track.artist, if (track.durationMs > 0) formatTime(track.durationMs) else "")
                    .filter { it.isNotEmpty() }.joinToString(" · "),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        IconButton(onClick = onMenu) { Icon(Icons.Filled.MoreVert, "Opções de ${track.title}") }
    }
}

@Composable
fun CardTile(card: Card, onClick: () -> Unit) {
    Column(Modifier.width(136.dp).clickable(onClick = onClick)) {
        Cover(card.cover, 136.dp, round = card.kind == "artist")
        Spacer(Modifier.height(6.dp))
        Text(card.title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
        Text(
            card.subtitle,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
fun SectionTitle(text: String) {
    Text(
        text,
        Modifier.padding(start = 16.dp, end = 16.dp, top = 20.dp, bottom = 8.dp),
        style = MaterialTheme.typography.titleLarge,
        fontWeight = FontWeight.Bold,
    )
}

@Composable
fun Centered(text: String, action: String? = null, onAction: () -> Unit = {}) {
    Column(
        Modifier.fillMaxSize().padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(text, textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)
        if (action != null) {
            Spacer(Modifier.height(12.dp))
            Button(onClick = onAction) { Text(action) }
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
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Bone(Modifier.size(52.dp))
                Column(Modifier.weight(1f).padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Bone(Modifier.fillMaxWidth(if (i % 2 == 0) 0.7f else 0.55f).height(14.dp))
                    Bone(Modifier.fillMaxWidth(0.35f).height(10.dp))
                }
            }
        }
    }
}

/** Capa grande no alto, como em playlist e artista. */
@Composable
fun DetailSkeleton(round: Boolean = false) {
    Column(Modifier.fillMaxWidth().wrapContentHeight(Alignment.Top, unbounded = true), horizontalAlignment = Alignment.CenterHorizontally) {
        Bone(Modifier.size(180.dp), if (round) CircleShape else RoundedCornerShape(8.dp))
        Spacer(Modifier.height(if (round) 60.dp else 88.dp))
        ListSkeleton()
    }
}

@Composable
fun LyricsSkeleton() {
    Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(24.dp)) {
        listOf(0.8f, 0.6f, 0.9f, 0.5f, 0.75f, 0.65f, 0.85f).forEach { Bone(Modifier.fillMaxWidth(it).height(22.dp)) }
    }
}
