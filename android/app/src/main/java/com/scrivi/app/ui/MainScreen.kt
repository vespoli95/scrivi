package com.scrivi.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.automirrored.filled.DriveFileMove
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDownward
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.CloudDone
import androidx.compose.material.icons.filled.CloudOff
import androidx.compose.material.icons.filled.CloudSync
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Palette
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.SubdirectoryArrowRight
import androidx.compose.material.icons.outlined.Flag
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.scrivi.app.data.CATEGORY_COLORS
import com.scrivi.app.data.CATEGORY_EMOJIS
import com.scrivi.app.data.Category
import com.scrivi.app.data.SyncCompletedItem
import com.scrivi.app.data.Todo
import com.scrivi.app.sync.SyncState
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun MainScreen(
    themeName: String,
    categories: List<Category>,
    todos: List<Todo>,
    syncState: SyncState,
    onRefreshSync: () -> Unit,
    onOpenSettings: () -> Unit,
    onAddCategory: (String, String) -> Unit,
    onSetCategoryIcon: (Long, String) -> Unit,
    onSetCategoryColor: (Long, String) -> Unit,
    onMoveCategory: (Long, Int) -> Unit,
    onDeleteCategory: (Long) -> Unit,
    onAddTodo: (Long, String) -> Unit,
    onToggleTodoDone: (Long, Boolean) -> Unit,
    onToggleTodoPriority: (Long, Boolean) -> Unit,
    onEditTodo: (Long, String) -> Unit,
    onMoveTodo: (Long, Long, Long?, Int) -> Unit,
    onDeleteTodo: (Long) -> Unit,
    completedItems: List<SyncCompletedItem> = emptyList(),
    onDeleteCompleted: () -> Unit = {},
    onDeleteArchivedItem: (String) -> Unit = {},
) {
    val palette = scriviPalette(themeName)
    val scope = rememberCoroutineScope()
    val pagerState = rememberPagerState(pageCount = { categories.size })

    val flatRowsByCategory = remember(todos) { buildFlatRowsByCategory(todos) }

    var pendingJumpToLast by remember { mutableStateOf(false) }
    LaunchedEffect(categories.size) {
        if (pendingJumpToLast && categories.isNotEmpty()) {
            pendingJumpToLast = false
            pagerState.animateScrollToPage(categories.lastIndex)
        } else if (categories.isNotEmpty() && pagerState.currentPage >= categories.size) {
            pagerState.scrollToPage(categories.lastIndex)
        }
    }

    var showAddCategoryDialog by remember { mutableStateOf(false) }
    var newCategoryName by remember { mutableStateOf("") }
    var newCategoryIcon by remember { mutableStateOf("") }

    var emojiPickerTarget by remember { mutableStateOf<EmojiTarget?>(null) }
    var colorPickerTarget by remember { mutableStateOf<Category?>(null) }
    var deleteCategoryTarget by remember { mutableStateOf<Category?>(null) }
    var editTodoTarget by remember { mutableStateOf<Todo?>(null) }
    var deleteTodoTarget by remember { mutableStateOf<Pair<Todo, Int>?>(null) }
    var actionSheetTodoId by remember { mutableStateOf<Long?>(null) }

    var showCompleted by rememberSaveable { mutableStateOf(false) }
    if (showCompleted) {
        ScriviTheme(themeName) {
            CompletedScreen(
                categories = categories,
                todos = todos,
                completedItems = completedItems,
                palette = palette,
                onBack = { showCompleted = false },
                onDeleteArchivedItem = onDeleteArchivedItem,
            )
        }
        return
    }

    ScriviTheme(themeName) {
        Scaffold(
        containerColor = palette.background,
        topBar = {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(palette.background)
                    .statusBarsPadding()
                    .padding(horizontal = 14.dp, vertical = 6.dp)
                    .testTag("top_bar"),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "scrivi",
                    color = palette.foreground,
                    fontSize = 22.sp,
                    fontWeight = FontWeight.Bold,
                    fontStyle = FontStyle.Italic,
                    modifier = Modifier.weight(1f),
                )
                IconButton(onClick = { showCompleted = true }) {
                    Icon(Icons.Default.History, contentDescription = "Completed items")
                }
                IconButton(onClick = onDeleteCompleted, enabled = todos.any { it.done }) {
                    Icon(Icons.Default.Delete, contentDescription = "Delete completed")
                }
                IconButton(onClick = onRefreshSync) {
                    val (icon, tint, desc) = when (syncState) {
                        SyncState.Disabled -> Triple(Icons.Default.CloudOff, palette.muted, "Sync disabled")
                        is SyncState.Idle -> Triple(Icons.Default.CloudDone, palette.primary, "Sync now")
                        SyncState.Syncing -> Triple(Icons.Default.CloudSync, palette.primary, "Syncing")
                        is SyncState.Error -> Triple(Icons.Default.CloudOff, Color(225, 85, 95), syncState.message)
                    }
                    Icon(imageVector = icon, contentDescription = desc, tint = tint)
                }
                IconButton(onClick = onOpenSettings) {
                    Icon(
                        imageVector = Icons.Default.Settings,
                        contentDescription = "Settings",
                        tint = palette.foreground,
                    )
                }
            }
        },
        bottomBar = {
            BottomThumbDock(
                categories = categories,
                pagerState = pagerState,
                themeName = themeName,
                palette = palette,
                onSelectPage = { index ->
                    scope.launch { pagerState.animateScrollToPage(index) }
                },
                onOpenAddCategory = { showAddCategoryDialog = true },
                onAddTodo = onAddTodo,
            )
        },
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            if (categories.isEmpty()) {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(24.dp),
                    verticalArrangement = Arrangement.Center,
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = "No categories yet.",
                        color = palette.foreground,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Spacer(modifier = Modifier.height(6.dp))
                    Text(
                        text = "Create a category below or pair with Desktop in Settings.",
                        color = palette.muted,
                        fontSize = 14.sp,
                    )
                    Spacer(modifier = Modifier.height(16.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Button(
                            onClick = { showAddCategoryDialog = true },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = palette.primary,
                                contentColor = palette.onPrimary,
                            ),
                        ) {
                            Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(modifier = Modifier.width(6.dp))
                            Text("New category")
                        }
                        OutlinedButton(onClick = onOpenSettings) {
                            Text("Pair phone", color = palette.foreground)
                        }
                    }
                }
            } else {
                HorizontalPager(
                    state = pagerState,
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                    pageSpacing = 10.dp,
                    modifier = Modifier.fillMaxSize(),
                ) { pageIndex ->
                    val category = categories[pageIndex]
                    val flatRows = flatRowsByCategory[category.id].orEmpty()

                    CategoryPageCard(
                        category = category,
                        catIndex = pageIndex,
                        catCount = categories.size,
                        flatRows = flatRows,
                        isRefreshing = syncState is SyncState.Syncing,
                        onRefreshSync = onRefreshSync,
                        themeName = themeName,
                        palette = palette,
                        onPickEmoji = { emojiPickerTarget = EmojiTarget.Existing(category) },
                        onPickColor = { colorPickerTarget = category },
                        onMoveLeft = {
                            onMoveCategory(category.id, (pageIndex - 1).coerceAtLeast(0))
                            scope.launch {
                                pagerState.animateScrollToPage((pageIndex - 1).coerceAtLeast(0))
                            }
                        },
                        onMoveRight = {
                            val target = (pageIndex + 1).coerceAtMost(categories.lastIndex)
                            onMoveCategory(category.id, target)
                            scope.launch { pagerState.animateScrollToPage(target) }
                        },
                        onDeleteCategory = { deleteCategoryTarget = category },
                        onToggleDone = onToggleTodoDone,
                        onTogglePriority = onToggleTodoPriority,
                        onOpenTodoActions = { todo -> actionSheetTodoId = todo.id },
                    )
                }
            }
        }
    }

    // Add Category dialog (in-window themed dialog)
    if (showAddCategoryDialog) {
        BackHandler { showAddCategoryDialog = false }
        val submitNewCategory = {
            if (newCategoryName.trim().isNotEmpty()) {
                pendingJumpToLast = true
                onAddCategory(newCategoryName, newCategoryIcon)
                newCategoryName = ""
                newCategoryIcon = ""
                showAddCategoryDialog = false
            }
        }
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black.copy(alpha = 0.50f))
                .clickable(onClick = { showAddCategoryDialog = false })
                .imePadding()
                .padding(24.dp),
            contentAlignment = Alignment.Center,
        ) {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = palette.overlay,
                border = BorderStroke(1.dp, palette.border),
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(enabled = false) {},
            ) {
                Column(modifier = Modifier.padding(20.dp)) {
                    Text(
                        text = "New category",
                        color = palette.foreground,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Spacer(modifier = Modifier.height(12.dp))
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Surface(
                            onClick = { emojiPickerTarget = EmojiTarget.NewCategory(newCategoryIcon) },
                            shape = RoundedCornerShape(6.dp),
                            color = palette.button,
                            border = BorderStroke(1.dp, palette.border),
                            modifier = Modifier.size(44.dp),
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Text(
                                    text = newCategoryIcon.ifEmpty { "+" },
                                    color = palette.foreground,
                                    fontSize = if (newCategoryIcon.isEmpty()) 20.sp else 22.sp,
                                )
                            }
                        }
                        CompactInputBox(
                            value = newCategoryName,
                            onValueChange = { newCategoryName = it },
                            placeholder = "Life, Money, Work...",
                            palette = palette,
                            modifier = Modifier
                                .weight(1f)
                                .heightIn(min = 44.dp),
                            fieldTag = "new_category_input",
                            onSubmit = submitNewCategory,
                        )
                    }
                    Spacer(modifier = Modifier.height(16.dp))
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.End,
                    ) {
                        TextButton(onClick = { showAddCategoryDialog = false }) {
                            Text("Cancel", color = palette.muted)
                        }
                        Spacer(modifier = Modifier.width(8.dp))
                        Button(
                            onClick = submitNewCategory,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = palette.primary,
                                contentColor = palette.onPrimary,
                            ),
                        ) {
                            Text("Add")
                        }
                    }
                }
            }
        }
    }

    // Thumb-reachable Bottom Sheet for Todo Actions (in-window overlay so BackHandler & screenshots work cleanly)
    val sheetTodo = actionSheetTodoId?.let { id -> todos.firstOrNull { it.id == id } }
    if (sheetTodo != null) {
        BackHandler { actionSheetTodoId = null }
        val catTodos = todos.filter { it.categoryId == sheetTodo.categoryId }
        val topTodos = catTodos
            .filter { it.parentId == null }
            .sortedWith(compareBy<Todo> { it.position }.thenBy { it.id })
        val children = catTodos.filter { it.parentId == sheetTodo.id }
        val siblings = if (sheetTodo.parentId == null) {
            topTodos
        } else {
            catTodos
                .filter { it.parentId == sheetTodo.parentId }
                .sortedWith(compareBy<Todo> { it.position }.thenBy { it.id })
        }
        val siblingIndex = siblings.indexOfFirst { it.id == sheetTodo.id }.coerceAtLeast(0)
        val topLevelParents = topTodos.filter { it.id != sheetTodo.id }
        val otherCategories = categories.filter { it.id != sheetTodo.categoryId }

        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black.copy(alpha = 0.50f))
                .clickable(onClick = { actionSheetTodoId = null }),
            contentAlignment = Alignment.BottomCenter,
        ) {
            Surface(
                shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp),
                color = palette.overlay,
                contentColor = palette.foreground,
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(enabled = false) {}
                    .navigationBarsPadding()
                    .testTag("todo_actions_sheet"),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .verticalScroll(rememberScrollState())
                        .padding(top = 10.dp, bottom = 16.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.CenterHorizontally)
                            .width(36.dp)
                            .height(4.dp)
                            .clip(RoundedCornerShape(2.dp))
                            .background(palette.border),
                    )
                    Spacer(modifier = Modifier.height(8.dp))
                    Text(
                        text = sheetTodo.title,
                        color = palette.foreground,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp),
                    )
                    HorizontalDivider(color = palette.border)

                    SheetActionRow(
                        icon = Icons.Default.Edit,
                        label = "Edit",
                        tint = palette.foreground,
                        onClick = {
                            actionSheetTodoId = null
                            editTodoTarget = sheetTodo
                        },
                    )

                    SheetActionRow(
                        icon = if (sheetTodo.highPriority) Icons.Filled.Flag else Icons.Outlined.Flag,
                        label = if (sheetTodo.highPriority) "Remove high priority" else "Mark as high priority",
                        tint = if (sheetTodo.highPriority) {
                            priorityHighlightColors(themeName).icon
                        } else {
                            palette.foreground
                        },
                        onClick = {
                            actionSheetTodoId = null
                            onToggleTodoPriority(sheetTodo.id, !sheetTodo.highPriority)
                        },
                    )

                    if (siblingIndex > 0) {
                        SheetActionRow(
                            icon = Icons.Default.ArrowUpward,
                            label = "Move up",
                            tint = palette.foreground,
                            onClick = {
                                actionSheetTodoId = null
                                onMoveTodo(
                                    sheetTodo.id,
                                    sheetTodo.categoryId,
                                    sheetTodo.parentId,
                                    siblingIndex - 1
                                )
                            },
                        )
                    }

                    if (siblingIndex + 1 < siblings.size) {
                        SheetActionRow(
                            icon = Icons.Default.ArrowDownward,
                            label = "Move down",
                            tint = palette.foreground,
                            onClick = {
                                actionSheetTodoId = null
                                onMoveTodo(
                                    sheetTodo.id,
                                    sheetTodo.categoryId,
                                    sheetTodo.parentId,
                                    siblingIndex + 1
                                )
                            },
                        )
                    }

                    if (sheetTodo.parentId != null) {
                        SheetActionRow(
                            icon = Icons.Default.ArrowUpward,
                            label = "Un-nest to top level",
                            tint = palette.foreground,
                            onClick = {
                                actionSheetTodoId = null
                                onMoveTodo(sheetTodo.id, sheetTodo.categoryId, null, topTodos.size)
                            },
                        )
                    } else if (children.isEmpty() && topLevelParents.isNotEmpty()) {
                        HorizontalDivider(
                            color = palette.border,
                            modifier = Modifier.padding(vertical = 4.dp)
                        )
                        Text(
                            text = "Nest under",
                            color = palette.muted,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.padding(horizontal = 20.dp, vertical = 6.dp),
                        )
                        FlowRow(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 20.dp, vertical = 4.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            for (parent in topLevelParents.take(8)) {
                                Surface(
                                    onClick = {
                                        actionSheetTodoId = null
                                        onMoveTodo(sheetTodo.id, sheetTodo.categoryId, parent.id, 0)
                                    },
                                    shape = RoundedCornerShape(16.dp),
                                    color = palette.button,
                                    border = BorderStroke(1.dp, palette.border),
                                ) {
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                                    ) {
                                        Icon(
                                            imageVector = Icons.Default.SubdirectoryArrowRight,
                                            contentDescription = null,
                                            tint = palette.muted,
                                            modifier = Modifier.size(15.dp),
                                        )
                                        Spacer(modifier = Modifier.width(4.dp))
                                        Text(
                                            text = parent.title,
                                            color = palette.foreground,
                                            fontSize = 13.sp,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                }
                            }
                        }
                    }

                    if (otherCategories.isNotEmpty()) {
                        HorizontalDivider(
                            color = palette.border,
                            modifier = Modifier.padding(vertical = 4.dp)
                        )
                        Text(
                            text = "Move to category",
                            color = palette.muted,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.padding(horizontal = 20.dp, vertical = 6.dp),
                        )
                        FlowRow(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 20.dp, vertical = 4.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            for (targetCat in otherCategories) {
                                Surface(
                                    onClick = {
                                        actionSheetTodoId = null
                                        onMoveTodo(sheetTodo.id, targetCat.id, null, 0)
                                    },
                                    shape = RoundedCornerShape(16.dp),
                                    color = categoryCardColor(targetCat.color, themeName),
                                    border = BorderStroke(1.dp, palette.border),
                                ) {
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                                    ) {
                                        Icon(
                                            imageVector = Icons.AutoMirrored.Filled.DriveFileMove,
                                            contentDescription = null,
                                            tint = palette.muted,
                                            modifier = Modifier.size(15.dp),
                                        )
                                        Spacer(modifier = Modifier.width(4.dp))
                                        Text(
                                            text = if (targetCat.icon.isEmpty()) targetCat.name else "${targetCat.icon} ${targetCat.name}",
                                            color = palette.foreground,
                                            fontSize = 13.sp,
                                        )
                                    }
                                }
                            }
                        }
                    }

                    HorizontalDivider(
                        color = palette.border,
                        modifier = Modifier.padding(vertical = 4.dp)
                    )
                    SheetActionRow(
                        icon = Icons.Default.Delete,
                        label = "Delete",
                        tint = Color(225, 85, 95),
                        onClick = {
                            actionSheetTodoId = null
                            if (children.isNotEmpty()) {
                                deleteTodoTarget = sheetTodo to children.size
                            } else {
                                onDeleteTodo(sheetTodo.id)
                            }
                        },
                    )
                }
            }
        }
    }

    // Emoji picker dialog
    emojiPickerTarget?.let { target ->
        val currentIcon = when (target) {
            is EmojiTarget.NewCategory -> target.selected
            is EmojiTarget.Existing -> target.category.icon
        }
        AlertDialog(
            onDismissRequest = { emojiPickerTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            title = { Text("Category emoji", fontWeight = FontWeight.SemiBold) },
            text = {
                LazyColumn(modifier = Modifier.height(300.dp)) {
                    itemsIndexed(CATEGORY_EMOJIS.chunked(6)) { _, row ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(vertical = 3.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            for (emoji in row) {
                                val selected = emoji == currentIcon
                                Surface(
                                    onClick = {
                                        when (target) {
                                            is EmojiTarget.NewCategory -> newCategoryIcon = emoji
                                            is EmojiTarget.Existing -> onSetCategoryIcon(target.category.id, emoji)
                                        }
                                        emojiPickerTarget = null
                                    },
                                    shape = RoundedCornerShape(6.dp),
                                    color = if (selected) palette.primary else palette.button,
                                    border = BorderStroke(1.dp, palette.border),
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(42.dp),
                                ) {
                                    Box(contentAlignment = Alignment.Center) {
                                        Text(text = emoji, fontSize = 20.sp)
                                    }
                                }
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    when (target) {
                        is EmojiTarget.NewCategory -> newCategoryIcon = ""
                        is EmojiTarget.Existing -> onSetCategoryIcon(target.category.id, "")
                    }
                    emojiPickerTarget = null
                }) {
                    Text("No icon", color = palette.primary)
                }
            },
            dismissButton = {
                TextButton(onClick = { emojiPickerTarget = null }) {
                    Text("Cancel", color = palette.muted)
                }
            },
        )
    }

    // Color picker dialog
    colorPickerTarget?.let { cat ->
        AlertDialog(
            onDismissRequest = { colorPickerTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            title = { Text("Category color", fontWeight = FontWeight.SemiBold) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (pair in CATEGORY_COLORS.chunked(2)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            for (name in pair) {
                                val value = if (name == "Default") "" else name
                                val selected = cat.color == value
                                Surface(
                                    onClick = {
                                        onSetCategoryColor(cat.id, value)
                                        colorPickerTarget = null
                                    },
                                    shape = RoundedCornerShape(6.dp),
                                    color = if (selected) palette.primary else categoryCardColor(value, themeName),
                                    border = BorderStroke(1.dp, palette.border),
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(40.dp),
                                ) {
                                    Box(contentAlignment = Alignment.Center) {
                                        Text(
                                            text = name,
                                            color = if (selected) palette.onPrimary else palette.foreground,
                                            fontWeight = FontWeight.Medium,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { colorPickerTarget = null }) {
                    Text("Cancel", color = palette.muted)
                }
            },
        )
    }

    // Delete category confirmation
    deleteCategoryTarget?.let { cat ->
        AlertDialog(
            onDismissRequest = { deleteCategoryTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            textContentColor = palette.foreground,
            title = { Text("Delete category?", fontWeight = FontWeight.SemiBold) },
            text = { Text("Delete ${cat.name} and all its todos? This cannot be undone.") },
            confirmButton = {
                Button(
                    onClick = {
                        onDeleteCategory(cat.id)
                        deleteCategoryTarget = null
                    },
                    colors = ButtonDefaults.buttonColors(
                        containerColor = palette.primary,
                        contentColor = palette.onPrimary,
                    ),
                ) {
                    Text("Yes")
                }
            },
            dismissButton = {
                TextButton(onClick = { deleteCategoryTarget = null }) {
                    Text("No", color = palette.muted)
                }
            },
        )
    }

    // Edit todo dialog (in-window themed dialog)
    editTodoTarget?.let { todo ->
        BackHandler { editTodoTarget = null }
        var draft by remember(todo.id) { mutableStateOf(todo.title) }
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black.copy(alpha = 0.50f))
                .clickable(onClick = { editTodoTarget = null })
                .imePadding()
                .padding(24.dp),
            contentAlignment = Alignment.Center,
        ) {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = palette.overlay,
                border = BorderStroke(1.dp, palette.border),
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(enabled = false) {},
            ) {
                Column(modifier = Modifier.padding(20.dp)) {
                    Text(
                        text = "Edit todo",
                        color = palette.foreground,
                        fontSize = 18.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Spacer(modifier = Modifier.height(12.dp))
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(palette.input)
                            .border(1.dp, palette.border, RoundedCornerShape(8.dp))
                            .padding(12.dp),
                    ) {
                        BasicTextField(
                            value = draft,
                            onValueChange = { draft = it },
                            textStyle = TextStyle(color = palette.foreground, fontSize = 15.sp),
                            cursorBrush = SolidColor(palette.primary),
                            keyboardOptions = KeyboardOptions(
                                capitalization = KeyboardCapitalization.Sentences,
                            ),
                            minLines = 3,
                            maxLines = 6,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                    Spacer(modifier = Modifier.height(16.dp))
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.End,
                    ) {
                        TextButton(onClick = { editTodoTarget = null }) {
                            Text("Cancel", color = palette.muted)
                        }
                        Spacer(modifier = Modifier.width(8.dp))
                        Button(
                            onClick = {
                                if (draft.trim().isNotEmpty()) {
                                    onEditTodo(todo.id, draft)
                                    editTodoTarget = null
                                }
                            },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = palette.primary,
                                contentColor = palette.onPrimary,
                            ),
                        ) {
                            Text("Save")
                        }
                    }
                }
            }
        }
    }

    // Delete parent todo confirmation
    deleteTodoTarget?.let { (todo, count) ->
        val noun = if (count == 1) "sub-item" else "sub-items"
        AlertDialog(
            onDismissRequest = { deleteTodoTarget = null },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            textContentColor = palette.foreground,
            title = { Text("Delete todo?", fontWeight = FontWeight.SemiBold) },
            text = { Text("Delete ${todo.title} and its $count $noun? This cannot be undone.") },
            confirmButton = {
                Button(
                    onClick = {
                        onDeleteTodo(todo.id)
                        deleteTodoTarget = null
                    },
                    colors = ButtonDefaults.buttonColors(
                        containerColor = palette.primary,
                        contentColor = palette.onPrimary,
                    ),
                ) {
                    Text("Yes")
                }
            },
            dismissButton = {
                TextButton(onClick = { deleteTodoTarget = null }) {
                    Text("No", color = palette.muted)
                }
            },
        )
    }
    }
}

private sealed class EmojiTarget {
    data class NewCategory(val selected: String) : EmojiTarget()
    data class Existing(val category: Category) : EmojiTarget()
}

@Composable
private fun CompletedScreen(
    categories: List<Category>,
    todos: List<Todo>,
    completedItems: List<SyncCompletedItem>,
    palette: ScriviPalette,
    onBack: () -> Unit,
    onDeleteArchivedItem: (String) -> Unit,
) {
    BackHandler(onBack = onBack)
    val days = remember(categories, todos, completedItems) {
        val categoriesById = categories.associateBy { it.id }
        val checked = todos.filter { it.done }.map { todo ->
            val category = categoriesById[todo.categoryId]
            SyncCompletedItem(
                syncId = todo.syncId,
                title = todo.title,
                categoryName = category?.name.orEmpty(),
                categoryIcon = category?.icon.orEmpty(),
                completedAt = todo.completedAt ?: todo.updatedAt,
                updatedAt = todo.updatedAt,
            ) to false
        }
        val zone = ZoneId.systemDefault()
        (completedItems.map { it to true } + checked)
            .sortedByDescending { (item, _) -> item.completedAt }
            .groupBy { (item, _) -> Instant.ofEpochMilli(item.completedAt).atZone(zone).toLocalDate() }
    }
    val dateFormatter = remember { DateTimeFormatter.ofLocalizedDate(FormatStyle.LONG) }
    Scaffold(
        containerColor = palette.background,
        topBar = {
            Row(
                modifier = Modifier.fillMaxWidth().statusBarsPadding().padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                }
                Text("Completed items", color = palette.foreground, fontSize = 22.sp)
            }
        },
    ) { padding ->
        if (days.isEmpty()) {
            Box(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.Center) {
                Text("No completed items yet", color = palette.muted)
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize().padding(padding),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
            ) {
                for ((date, entries) in days) {
                    item {
                        Text(
                            date.format(dateFormatter),
                            modifier = Modifier.padding(top = 12.dp, bottom = 6.dp),
                            color = palette.foreground,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                    items(entries, key = { (entry, archived) -> "$archived:${entry.syncId}" }) { (entry, archived) ->
                        Row(
                            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(entry.title, color = palette.foreground)
                                val category = listOf(entry.categoryIcon, entry.categoryName)
                                    .filter { it.isNotEmpty() }.joinToString(" ")
                                if (category.isNotEmpty()) Text(category, color = palette.muted, fontSize = 12.sp)
                            }
                            if (archived) {
                                IconButton(onClick = { onDeleteArchivedItem(entry.syncId) }) {
                                    Icon(Icons.Default.Delete, contentDescription = "Delete ${entry.title} from history")
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SheetActionRow(
    icon: ImageVector,
    label: String,
    tint: Color,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = tint,
            modifier = Modifier.size(20.dp),
        )
        Spacer(modifier = Modifier.width(14.dp))
        Text(
            text = label,
            color = tint,
            fontSize = 15.sp,
            fontWeight = FontWeight.Medium,
        )
    }
}

@Composable
private fun CompactInputBox(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    palette: ScriviPalette,
    modifier: Modifier = Modifier,
    fieldTag: String? = null,
    onSubmit: () -> Unit,
) {
    val focusRequester = remember { FocusRequester() }
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(8.dp))
            .background(palette.input)
            .border(1.dp, palette.border, RoundedCornerShape(8.dp))
            .clickable { focusRequester.requestFocus() }
            .padding(horizontal = 12.dp, vertical = 10.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (value.isEmpty()) {
            Text(
                text = placeholder,
                color = palette.muted,
                fontSize = 15.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            textStyle = TextStyle(color = palette.foreground, fontSize = 15.sp),
            cursorBrush = SolidColor(palette.primary),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { onSubmit() }),
            modifier = Modifier
                .fillMaxWidth()
                .focusRequester(focusRequester)
                .then(if (fieldTag != null) Modifier.testTag(fieldTag) else Modifier),
        )
    }
}

@Composable
private fun BottomThumbDock(
    categories: List<Category>,
    pagerState: PagerState,
    themeName: String,
    palette: ScriviPalette,
    onSelectPage: (Int) -> Unit,
    onOpenAddCategory: () -> Unit,
    onAddTodo: (Long, String) -> Unit,
) {
    val activeCategory = categories.getOrNull(pagerState.currentPage)
    val todoDrafts = remember { mutableStateMapOf<Long, String>() }

    Surface(
        color = palette.surface,
        modifier = Modifier
            .fillMaxWidth()
            .navigationBarsPadding()
            .imePadding(),
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            HorizontalDivider(color = palette.border)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                // Category switcher strip in thumb zone
                LazyRow(
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("category_bar"),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    itemsIndexed(categories, key = { _, c -> c.id }) { index, cat ->
                        val selected = index == pagerState.currentPage
                        Surface(
                            onClick = { onSelectPage(index) },
                            shape = RoundedCornerShape(17.dp),
                            color = if (selected) {
                                palette.primary
                            } else {
                                categoryCardColor(cat.color, themeName)
                            },
                            border = if (selected) null else BorderStroke(1.dp, palette.border),
                            modifier = Modifier
                                .height(34.dp)
                                .testTag("category_chip_${cat.name}"),
                        ) {
                            Box(
                                contentAlignment = Alignment.Center,
                                modifier = Modifier.padding(horizontal = 12.dp),
                            ) {
                                Text(
                                    text = if (cat.icon.isEmpty()) cat.name else "${cat.icon} ${cat.name}",
                                    color = if (selected) palette.onPrimary else palette.foreground,
                                    fontSize = 13.sp,
                                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }

                    item(key = "add_category_chip") {
                        Surface(
                            onClick = onOpenAddCategory,
                            shape = RoundedCornerShape(17.dp),
                            color = palette.button,
                            border = BorderStroke(1.dp, palette.border),
                            modifier = Modifier
                                .height(34.dp)
                                .testTag("add_category_chip"),
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                modifier = Modifier.padding(horizontal = 11.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Default.Add,
                                    contentDescription = "New category",
                                    tint = palette.foreground,
                                    modifier = Modifier.size(16.dp),
                                )
                                Spacer(modifier = Modifier.width(3.dp))
                                Text(
                                    text = "Category",
                                    color = palette.foreground,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.Medium,
                                )
                            }
                        }
                    }
                }

                // Bottom thumb-level todo composer
                if (activeCategory != null) {
                    BottomTodoComposer(
                        category = activeCategory,
                        draft = todoDrafts[activeCategory.id] ?: "",
                        palette = palette,
                        onDraftChange = { todoDrafts[activeCategory.id] = it },
                        onSubmit = { text ->
                            onAddTodo(activeCategory.id, text)
                            todoDrafts[activeCategory.id] = ""
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun BottomTodoComposer(
    category: Category,
    draft: String,
    palette: ScriviPalette,
    onDraftChange: (String) -> Unit,
    onSubmit: (String) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        CompactInputBox(
            value = draft,
            onValueChange = onDraftChange,
            placeholder = "Add to ${category.name}...",
            palette = palette,
            modifier = Modifier
                .weight(1f)
                .heightIn(min = 44.dp)
                .testTag("todo_input_box"),
            fieldTag = "todo_input",
            onSubmit = {
                if (draft.trim().isNotEmpty()) {
                    onSubmit(draft)
                }
            },
        )
        Surface(
            onClick = {
                if (draft.trim().isNotEmpty()) {
                    onSubmit(draft)
                }
            },
            shape = RoundedCornerShape(8.dp),
            color = palette.primary,
            modifier = Modifier
                .size(44.dp)
                .testTag("todo_add_button"),
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(
                    imageVector = Icons.Default.Add,
                    contentDescription = "Add todo",
                    tint = palette.onPrimary,
                    modifier = Modifier.size(22.dp),
                )
            }
        }
    }
}

private fun buildFlatRowsByCategory(todos: List<Todo>): Map<Long, List<FlatTodoRow>> {
    if (todos.isEmpty()) return emptyMap()
    val comparator = compareBy<Todo> { it.position }.thenBy { it.id }
    return todos.groupBy { it.categoryId }.mapValues { (_, catTodos) ->
        val topTodos = catTodos.filter { it.parentId == null }.sortedWith(comparator)
        val childrenByParent = catTodos
            .filter { it.parentId != null }
            .groupBy { it.parentId!! }
            .mapValues { (_, children) -> children.sortedWith(comparator) }
        buildList(catTodos.size) {
            for (parent in topTodos) {
                val children = childrenByParent[parent.id].orEmpty()
                add(FlatTodoRow(parent, isChild = false, hasChildren = children.isNotEmpty()))
                for (child in children) {
                    add(FlatTodoRow(child, isChild = true, hasChildren = false))
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CategoryPageCard(
    category: Category,
    catIndex: Int,
    catCount: Int,
    flatRows: List<FlatTodoRow>,
    isRefreshing: Boolean,
    onRefreshSync: () -> Unit,
    themeName: String,
    palette: ScriviPalette,
    onPickEmoji: () -> Unit,
    onPickColor: () -> Unit,
    onMoveLeft: () -> Unit,
    onMoveRight: () -> Unit,
    onDeleteCategory: () -> Unit,
    onToggleDone: (Long, Boolean) -> Unit,
    onTogglePriority: (Long, Boolean) -> Unit,
    onOpenTodoActions: (Todo) -> Unit,
) {
    val fill = categoryCardColor(category.color, themeName)
    var menuExpanded by remember { mutableStateOf(false) }

    Surface(
        shape = RoundedCornerShape(12.dp),
        color = fill,
        border = BorderStroke(1.dp, palette.border),
        modifier = Modifier.fillMaxSize(),
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            // Compact category card header
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Surface(
                    onClick = onPickEmoji,
                    shape = RoundedCornerShape(8.dp),
                    color = palette.button,
                    border = BorderStroke(1.dp, palette.border),
                    modifier = Modifier.size(36.dp),
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Text(
                            text = category.icon.ifEmpty { "+" },
                            color = palette.foreground,
                            fontSize = if (category.icon.isEmpty()) 18.sp else 19.sp,
                        )
                    }
                }
                Spacer(modifier = Modifier.width(10.dp))
                Text(
                    text = category.name,
                    color = palette.foreground,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                IconButton(onClick = onPickColor, modifier = Modifier.size(36.dp)) {
                    Icon(
                        imageVector = Icons.Default.Palette,
                        contentDescription = "Category color",
                        tint = palette.muted,
                        modifier = Modifier.size(20.dp),
                    )
                }
                Box {
                    IconButton(onClick = { menuExpanded = true }, modifier = Modifier.size(36.dp)) {
                        Icon(
                            imageVector = Icons.Default.MoreVert,
                            contentDescription = "Category options",
                            tint = palette.muted,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                    DropdownMenu(
                        expanded = menuExpanded,
                        onDismissRequest = { menuExpanded = false },
                        containerColor = palette.overlay,
                    ) {
                        DropdownMenuItem(
                            text = { Text("Move left") },
                            enabled = catIndex > 0,
                            leadingIcon = { Icon(Icons.AutoMirrored.Filled.ArrowBack, null) },
                            onClick = {
                                menuExpanded = false
                                onMoveLeft()
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Move right") },
                            enabled = catIndex + 1 < catCount,
                            leadingIcon = { Icon(Icons.AutoMirrored.Filled.ArrowForward, null) },
                            onClick = {
                                menuExpanded = false
                                onMoveRight()
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Delete category", color = Color(225, 85, 95)) },
                            leadingIcon = {
                                Icon(
                                    Icons.Default.Delete,
                                    null,
                                    tint = Color(225, 85, 95),
                                )
                            },
                            onClick = {
                                menuExpanded = false
                                onDeleteCategory()
                            },
                        )
                    }
                }
            }

            HorizontalDivider(color = palette.border)

            PullToRefreshBox(
                isRefreshing = isRefreshing,
                onRefresh = onRefreshSync,
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
            ) {
                if (flatRows.isEmpty()) {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(20.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = "No todos yet. Add one below.",
                            color = palette.muted,
                            fontSize = 15.sp,
                        )
                    }
                } else {
                    LazyColumn(
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 10.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                        modifier = Modifier.fillMaxSize(),
                    ) {
                        itemsIndexed(
                            items = flatRows,
                            key = { _, row -> row.todo.id },
                            contentType = { _, row -> if (row.isChild) "child" else "parent" },
                        ) { _, row ->
                            TodoRowItem(
                                item = row.todo,
                                isChild = row.isChild,
                                hasChildren = row.hasChildren,
                                themeName = themeName,
                                palette = palette,
                                onToggleDone = { onToggleDone(row.todo.id, !row.todo.done) },
                                onTogglePriority = {
                                    onTogglePriority(row.todo.id, !row.todo.highPriority)
                                },
                                onOpenActions = { onOpenTodoActions(row.todo) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Immutable
private data class FlatTodoRow(
    val todo: Todo,
    val isChild: Boolean,
    val hasChildren: Boolean,
)

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TodoRowItem(
    item: Todo,
    isChild: Boolean,
    hasChildren: Boolean,
    themeName: String,
    palette: ScriviPalette,
    onToggleDone: () -> Unit,
    onTogglePriority: () -> Unit,
    onOpenActions: () -> Unit,
) {
    val highlight = priorityHighlightColors(themeName)
    val rowBg = when {
        item.highPriority -> highlight.fill
        hasChildren -> palette.foreground.copy(alpha = 0.07f)
        else -> Color.Transparent
    }
    val rowBorder = if (item.highPriority) BorderStroke(1.dp, highlight.border) else null

    val rowContainerModifier = if (isChild) {
        Modifier
            .fillMaxWidth()
            .drawBehind {
                val x = 12.dp.toPx()
                drawLine(
                    color = palette.border,
                    start = Offset(x, 0f),
                    end = Offset(x, size.height),
                    strokeWidth = 1.5.dp.toPx(),
                )
            }
            .padding(start = 24.dp)
    } else {
        Modifier.fillMaxWidth()
    }

    Box(modifier = rowContainerModifier) {
        Surface(
            shape = RoundedCornerShape(8.dp),
            color = rowBg,
            border = rowBorder,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(8.dp))
                .combinedClickable(
                    onClick = onToggleDone,
                    onLongClick = onOpenActions,
                )
                .testTag("todo_row_${item.title}"),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 4.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(40.dp)
                        .clickable(onClick = onToggleDone),
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .size(22.dp)
                            .clip(RoundedCornerShape(5.dp))
                            .background(if (item.done) palette.primary else palette.input)
                            .border(
                                width = 1.5.dp,
                                color = if (item.done) palette.primary else palette.border,
                                shape = RoundedCornerShape(5.dp),
                            ),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (item.done) {
                            Icon(
                                imageVector = Icons.Default.Check,
                                contentDescription = "Done",
                                tint = palette.onPrimary,
                                modifier = Modifier.size(15.dp),
                            )
                        }
                    }
                }

                Spacer(modifier = Modifier.width(4.dp))

                Text(
                    text = item.title,
                    color = if (item.done) palette.muted else palette.foreground,
                    fontSize = 16.sp,
                    textDecoration = if (item.done) TextDecoration.LineThrough else TextDecoration.None,
                    modifier = Modifier
                        .weight(1f)
                        .padding(vertical = 8.dp),
                )

                IconButton(
                    onClick = onTogglePriority,
                    modifier = Modifier.size(38.dp),
                ) {
                    Icon(
                        imageVector = if (item.highPriority) Icons.Filled.Flag else Icons.Outlined.Flag,
                        contentDescription = "Priority",
                        tint = if (item.highPriority) highlight.icon else palette.muted,
                        modifier = Modifier.size(19.dp),
                    )
                }

                IconButton(
                    onClick = onOpenActions,
                    modifier = Modifier
                        .size(38.dp)
                        .testTag("todo_menu_${item.title}"),
                ) {
                    Icon(
                        imageVector = Icons.Default.MoreVert,
                        contentDescription = "Todo actions",
                        tint = palette.muted,
                        modifier = Modifier.size(19.dp),
                    )
                }
            }
        }
    }
}
