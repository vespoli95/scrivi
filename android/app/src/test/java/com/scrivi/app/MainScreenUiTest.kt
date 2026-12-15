package com.scrivi.app

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.activity.ComponentActivity
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import com.scrivi.app.data.APP_THEMES
import com.scrivi.app.data.Category
import com.scrivi.app.data.Todo
import com.scrivi.app.sync.SyncState
import com.scrivi.app.ui.MainScreen
import com.scrivi.app.ui.scriviColorScheme
import com.scrivi.app.ui.scriviPalette
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xhdpi")
class MainScreenUiTest {

    @get:Rule
    val composeRule = createAndroidComposeRule<ComponentActivity>()

    private fun sampleCategories() = listOf(
        Category(1L, "c-life", "Life", "🏠", "Lavender", 0L, null, null, 100L),
        Category(2L, "c-work", "Work", "💼", "Ocean", 1L, null, null, 100L),
        Category(3L, "c-shop", "Shop", "🛒", "Sage", 2L, null, null, 100L),
    )

    private fun sampleTodos() = listOf(
        Todo(10L, "t-1", "Groceries", false, 1L, null, 0L, false, 100L),
        Todo(11L, "t-2", "Oat milk & coffee beans", false, 1L, 10L, 0L, false, 100L),
        Todo(12L, "t-3", "Pay electricity bill", false, 1L, null, 1L, true, 100L),
        Todo(13L, "t-4", "Book dentist checkup", true, 1L, null, 2L, false, 100L),
        Todo(20L, "t-5", "Review Android PR", false, 2L, null, 0L, true, 100L),
    )

    private fun saveScreenshot(filename: String) {
        composeRule.waitForIdle()
        val outDir = File(
            System.getProperty("scrivi.screenshots.dir") ?: "../../screenshots"
        ).apply { mkdirs() }
        val file = File(outDir, filename)
        val bitmap = try {
            composeRule.onRoot().captureToImage().asAndroidBitmap()
        } catch (_: Throwable) {
            val decor = composeRule.activity.window.decorView
            val bmp = Bitmap.createBitmap(
                decor.width.coerceAtLeast(1),
                decor.height.coerceAtLeast(1),
                Bitmap.Config.ARGB_8888
            )
            decor.draw(Canvas(bmp))
            bmp
        }
        file.outputStream().use { stream ->
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, stream)
        }
        assertTrue("Screenshot was not written: ${file.absolutePath}", file.length() > 0L)
    }

    @Test
    fun thumbZoneErgonomics_inputAndCategoryBarAreAtBottom() {
        composeRule.setContent {
            MainScreen(
                themeName = "Pastel",
                categories = sampleCategories(),
                todos = sampleTodos(),
                syncState = SyncState.Idle(100L),
                onRefreshSync = {},
                onOpenSettings = {},
                onAddCategory = { _, _ -> },
                onSetCategoryIcon = { _, _ -> },
                onSetCategoryColor = { _, _ -> },
                onMoveCategory = { _, _ -> },
                onDeleteCategory = {},
                onAddTodo = { _, _ -> },
                onToggleTodoDone = { _, _ -> },
                onToggleTodoPriority = { _, _ -> },
                onEditTodo = { _, _ -> },
                onMoveTodo = { _, _, _, _ -> },
                onDeleteTodo = {},
            )
        }

        val rootBounds = composeRule.onRoot().getBoundsInRoot()
        val rootHeight = rootBounds.bottom - rootBounds.top
        val topBarBounds = composeRule.onNodeWithTag("top_bar").getBoundsInRoot()
        val categoryBarBounds = composeRule.onNodeWithTag("category_bar").getBoundsInRoot()
        val inputBounds = composeRule.onNodeWithTag("todo_input_box").getBoundsInRoot()
        val addButtonBounds = composeRule.onNodeWithTag("todo_add_button").getBoundsInRoot()

        assertTrue(
            "Top bar should stay near top: ${topBarBounds.bottom} vs $rootHeight",
            topBarBounds.bottom < rootHeight * 0.15f
        )
        assertTrue(
            "Todo input should sit in bottom thumb zone (> 80% down): ${inputBounds.top} vs $rootHeight",
            inputBounds.top > rootHeight * 0.80f
        )
        assertTrue(
            "Add button should sit in bottom thumb zone: ${addButtonBounds.top} vs $rootHeight",
            addButtonBounds.top > rootHeight * 0.80f
        )
        assertTrue(
            "Todo input should be at least 40dp tall: ${inputBounds.bottom - inputBounds.top}",
            (inputBounds.bottom - inputBounds.top) >= 40.dp
        )
        assertTrue(
            "Category bar should sit in lower third and above todo input: ${categoryBarBounds.top}..${categoryBarBounds.bottom} vs ${inputBounds.top}",
            categoryBarBounds.top > rootHeight * 0.65f && categoryBarBounds.bottom <= inputBounds.top
        )

        saveScreenshot("main_screen_pastel.png")
    }

    @Test
    fun addingTodoFromBottomBar_andSwitchingCategories() {
        var addedTodo: Pair<Long, String>? = null
        composeRule.setContent {
            MainScreen(
                themeName = "Pastel",
                categories = sampleCategories(),
                todos = sampleTodos(),
                syncState = SyncState.Disabled,
                onRefreshSync = {},
                onOpenSettings = {},
                onAddCategory = { _, _ -> },
                onSetCategoryIcon = { _, _ -> },
                onSetCategoryColor = { _, _ -> },
                onMoveCategory = { _, _ -> },
                onDeleteCategory = {},
                onAddTodo = { catId, title -> addedTodo = catId to title },
                onToggleTodoDone = { _, _ -> },
                onToggleTodoPriority = { _, _ -> },
                onEditTodo = { _, _ -> },
                onMoveTodo = { _, _, _, _ -> },
                onDeleteTodo = {},
            )
        }

        composeRule.onNodeWithTag("todo_input").performTextInput("Buy coffee")
        composeRule.onNodeWithTag("todo_add_button").performClick()
        assertEquals(1L to "Buy coffee", addedTodo)

        composeRule.onNodeWithTag("category_chip_Work").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Review Android PR").assertIsDisplayed()
    }

    @Test
    fun todoActionBottomSheet_opensAndTriggersEdit() {
        var edited: Pair<Long, String>? = null
        composeRule.setContent {
            MainScreen(
                themeName = "Pastel",
                categories = sampleCategories(),
                todos = sampleTodos(),
                syncState = SyncState.Idle(100L),
                onRefreshSync = {},
                onOpenSettings = {},
                onAddCategory = { _, _ -> },
                onSetCategoryIcon = { _, _ -> },
                onSetCategoryColor = { _, _ -> },
                onMoveCategory = { _, _ -> },
                onDeleteCategory = {},
                onAddTodo = { _, _ -> },
                onToggleTodoDone = { _, _ -> },
                onToggleTodoPriority = { _, _ -> },
                onEditTodo = { id, title -> edited = id to title },
                onMoveTodo = { _, _, _, _ -> },
                onDeleteTodo = {},
            )
        }

        val rootBounds = composeRule.onRoot().getBoundsInRoot()
        val rootHeight = rootBounds.bottom - rootBounds.top

        composeRule.onNodeWithTag("todo_menu_Pay electricity bill").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Edit").assertIsDisplayed()
        composeRule.onNodeWithText("Remove high priority").assertIsDisplayed()
        composeRule.onNodeWithText("Delete").assertIsDisplayed()
        val sheetBounds = composeRule.onNodeWithTag("todo_actions_sheet").getBoundsInRoot()
        assertTrue(
            "Action sheet should sit at the bottom of the screen: ${sheetBounds.bottom} vs $rootHeight",
            sheetBounds.bottom >= rootHeight * 0.90f && sheetBounds.top > rootHeight * 0.35f
        )

        saveScreenshot("todo_actions_sheet.png")

        composeRule.onNodeWithText("Edit").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Edit todo").assertIsDisplayed()
        composeRule.onNodeWithText("Save").performClick()
        assertEquals(12L to "Pay electricity bill", edited)
    }

    @Test
    fun lightTheme_rendersCleanly() {
        composeRule.setContent {
            MainScreen(
                themeName = "Light",
                categories = sampleCategories(),
                todos = sampleTodos(),
                syncState = SyncState.Idle(100L),
                onRefreshSync = {},
                onOpenSettings = {},
                onAddCategory = { _, _ -> },
                onSetCategoryIcon = { _, _ -> },
                onSetCategoryColor = { _, _ -> },
                onMoveCategory = { _, _ -> },
                onDeleteCategory = {},
                onAddTodo = { _, _ -> },
                onToggleTodoDone = { _, _ -> },
                onToggleTodoPriority = { _, _ -> },
                onEditTodo = { _, _ -> },
                onMoveTodo = { _, _, _, _ -> },
                onDeleteTodo = {},
            )
        }

        composeRule.onNodeWithText("Pay electricity bill").assertIsDisplayed()
        saveScreenshot("main_screen_light.png")
    }

    private fun relativeLuminance(color: Color): Double {
        fun channel(v: Float): Double {
            val d = v.toDouble()
            return if (d <= 0.04045) d / 12.92 else ((d + 0.055) / 1.055).pow(2.4)
        }
        return 0.2126 * channel(color.red) + 0.7152 * channel(color.green) + 0.0722 * channel(color.blue)
    }

    private fun contrastRatio(a: Color, b: Color): Double {
        val la = relativeLuminance(a)
        val lb = relativeLuminance(b)
        return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
    }

    @Test
    fun colorSchemes_meetWcagTextContrast() {
        for (theme in APP_THEMES) {
            val scheme = scriviColorScheme(scriviPalette(theme))
            for ((fg, bg, label) in listOf(
                Triple(scheme.onSurface, scheme.surface, "onSurface/surface"),
                Triple(scheme.onSurface, scheme.surfaceVariant, "onSurface/surfaceVariant"),
                Triple(scheme.onSurface, scheme.surfaceContainer, "onSurface/surfaceContainer"),
                Triple(scheme.onBackground, scheme.background, "onBackground/background"),
                Triple(scheme.onPrimary, scheme.primary, "onPrimary/primary"),
            )) {
                val ratio = contrastRatio(fg, bg)
                assertTrue(
                    "$theme $label contrast $ratio is below 4.5",
                    ratio >= 4.5
                )
            }
        }
    }

    @Test
    fun newCategoryDialog_acceptsInputAndSubmits() {
        var addedCategory: Pair<String, String>? = null
        composeRule.setContent {
            MainScreen(
                themeName = "Pastel",
                categories = sampleCategories(),
                todos = sampleTodos(),
                syncState = SyncState.Disabled,
                onRefreshSync = {},
                onOpenSettings = {},
                onAddCategory = { name, icon -> addedCategory = name to icon },
                onSetCategoryIcon = { _, _ -> },
                onSetCategoryColor = { _, _ -> },
                onMoveCategory = { _, _ -> },
                onDeleteCategory = {},
                onAddTodo = { _, _ -> },
                onToggleTodoDone = { _, _ -> },
                onToggleTodoPriority = { _, _ -> },
                onEditTodo = { _, _ -> },
                onMoveTodo = { _, _, _, _ -> },
                onDeleteTodo = {},
            )
        }

        composeRule.onNodeWithTag("add_category_chip").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("new_category_input").assertIsDisplayed()
        composeRule.onNodeWithTag("new_category_input").performTextInput("Errands")
        composeRule.onNodeWithText("Add").performClick()
        assertEquals("Errands" to "", addedCategory)
    }
}
