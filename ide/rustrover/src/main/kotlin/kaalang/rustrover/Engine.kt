package kaalang.rustrover

import com.intellij.lang.ExpressionTypeProvider
import com.intellij.lang.LanguageExpressionTypes
import com.intellij.openapi.application.ReadAction
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.text.StringUtil
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiFile
import com.intellij.psi.PsiNameIdentifierOwner
import com.intellij.psi.PsiNamedElement
import com.intellij.psi.PsiPolyVariantReference
import com.intellij.psi.util.PsiTreeUtil
import org.rust.lang.core.macros.findExpansionElements
import org.rust.lang.core.macros.findNavigationTargetIfMacroExpansion
import org.rust.lang.core.psi.RsImplItem
import org.rust.lang.core.psi.RsLetDecl
import org.rust.lang.core.psi.RsPatBinding
import org.rust.lang.core.psi.RsSelfParameter
import org.rust.lang.core.psi.RsTypeReference
import org.rust.lang.core.psi.RsValueParameter
import org.rust.lang.core.types.normType
import org.rust.lang.core.types.ty.Ty
import org.rust.lang.core.types.ty.TyAdt
import org.rust.lang.core.types.ty.TyArray
import org.rust.lang.core.types.ty.TyRef
import org.rust.lang.core.types.ty.TySlice
import org.rust.lang.core.types.ty.TyTuple
import org.rust.lang.core.types.type

// What RustRover's engine knows at a place of a `#[kaa]` item. The platform
// reads such an item as written: a block's binding is the closure it is
// written as, and a relationship target is no path at all. The Rust plugin
// maps a token into the macro's expansion, where both resolve, but only a
// token the expansion copies from the source: a wire's capture, not the
// binding of its producer, which the expansion renames.

/**
 * Reads `read` once RustRover has indexed the project and committed the documents, whose text the
 * page counts its offsets in; never on the UI thread.
 */
fun <T> smartRead(project: Project, read: () -> T): T =
    ReadAction.nonBlocking<T>(read)
        .inSmartMode(project)
        .withDocumentsCommitted(project)
        .executeSynchronously()

/** The elements the expansion copies the token at `offset` of `file` into. */
private fun copies(file: PsiFile, offset: Int): List<PsiElement> =
    file.findElementAt(offset)?.findExpansionElements().orEmpty()

/** An element of an expansion as the source declares it. */
private fun source(element: PsiElement): PsiElement =
    element.findNavigationTargetIfMacroExpansion() ?: element

private fun resolve(file: PsiFile, offset: Int): List<PsiElement> =
    when (val reference = file.findReferenceAt(offset)) {
        null -> emptyList()
        is PsiPolyVariantReference -> reference.multiResolve(false).mapNotNull { it.element }
        else -> listOfNotNull(reference.resolve())
    }

/**
 * Where the name at `offset` of `file` leads, in the source. A declaration's own name, where a
 * `Self` target points, leads to the declaration, as rust-analyzer's does.
 */
fun definitions(file: PsiFile, offset: Int): List<PsiElement> =
    resolve(file, offset)
        .ifEmpty {
            copies(file, offset).flatMap { resolve(it.containingFile, it.textRange.startOffset) }
        }
        .ifEmpty { listOfNotNull(file.findElementAt(offset)?.let(::declaration)) }
        .map(::source)
        .distinct()

/** The declaration `name` is the name of. */
private fun declaration(name: PsiElement): PsiElement? =
    (name.parent as? PsiNameIdentifierOwner)?.takeIf { it.nameIdentifier == name }

/** The binding a wire's capture at `offset` makes in the expansion. */
private fun captured(file: PsiFile, offset: Int): PsiNameIdentifierOwner? =
    copies(file, offset).firstNotNullOfOrNull { copy ->
        (copy.parent as? PsiNameIdentifierOwner)?.takeIf { it.nameIdentifier == copy }
    }

/**
 * The type of the wire bound at `offset`, as the editor's type info writes it: a parameter's as its
 * signature declares it, any other wire's at a capture in `captures`.
 */
fun wireType(file: PsiFile, offset: Int, captures: List<Int>): String? =
    file.findElementAt(offset)?.let(::parameterType)?.first
        ?: captures.firstNotNullOfOrNull { captured(file, it)?.let(::capturedType) }

/**
 * The type a parameter at `element` declares, as text and as the reference that names it; a
 * receiver's is its impl's type behind the receiver's reference. The platform reads a `#[kaa]`
 * item's parameter as written, so a parameter's type comes from its signature.
 */
private fun parameterType(element: PsiElement): Pair<String, PsiElement>? {
    PsiTreeUtil.getParentOfType(element, RsValueParameter::class.java)?.typeReference?.let {
        return it.text to it
    }
    val receiver = PsiTreeUtil.getParentOfType(element, RsSelfParameter::class.java) ?: return null
    receiver.typeReference?.let {
        return it.text to it
    }
    val type = PsiTreeUtil.getParentOfType(receiver, RsImplItem::class.java)?.typeReference
    // The receiver's text starts with its attributes; its reference runs from `&` or `mut`.
    val origin = receiver.textRange.startOffset
    val start = (receiver.and ?: receiver.mut ?: receiver.self).textRange.startOffset
    val reference =
        receiver.text.substring(start - origin, receiver.self.textRange.startOffset - origin)
    return type?.let { receiverType(reference, it.text) to it }
}

/** A receiver's type: `&mut Order` for `&mut self` in `impl Order`. */
fun receiverType(reference: String, type: String): String {
    val borrow = reference.trim().takeIf { it.startsWith("&") } ?: return type
    return if (borrow == "&") "&$type" else "$borrow $type"
}

/** The type of the wire a capture's binding holds: a borrow binds a reference to it. */
private fun capturedType(binding: PsiNameIdentifierOwner): String? {
    val type = binding.nameIdentifier?.let(::typeAt) ?: return null
    val value = PsiTreeUtil.getParentOfType(binding, RsLetDecl::class.java)?.expr?.text.orEmpty()
    return if (value.startsWith("&")) referent(type) else type
}

/** The type a reference type refers to: `i32` for `&mut i32`. */
fun referent(type: String): String =
    type.removePrefix("&").trimStart().removePrefix("mut ").trimStart()

private fun typeAt(name: PsiElement): String? =
    LanguageExpressionTypes.INSTANCE.allForLanguage(name.language).firstNotNullOfOrNull { any ->
        @Suppress("UNCHECKED_CAST") val provider = any as ExpressionTypeProvider<PsiElement>
        provider.getExpressionsAt(name).firstOrNull()?.let {
            typeText(provider.getInformationHint(it))
        }
    }

/** A type info hint as plain text, `null` for a type the engine has not inferred. */
fun typeText(hint: String): String? =
    StringUtil.unescapeXmlEntities(hint.replace(Regex("<[^>]*>"), "")).trim().takeUnless {
        it.isEmpty() || "<unknown>" in it
    }

/**
 * The declarations of the types the type of the wire bound at `offset` names, outermost first:
 * `Vec` and `Order` for `Vec<Order>`, or only those called `name` when any is. A parameter's type
 * is as its signature declares it, any other wire's that of its binding at a capture in `captures`;
 * the platform's own type declaration gives only the outermost.
 */
fun typeDeclarations(
    file: PsiFile,
    offset: Int,
    captures: List<Int>,
    name: String? = null,
): List<PsiElement> {
    val type =
        (file.findElementAt(offset)?.let(::parameterType)?.second as? RsTypeReference)?.normType
            ?: captures.firstNotNullOfOrNull { (captured(file, it) as? RsPatBinding)?.type }
            ?: return emptyList()
    val all = declarations(type)
    val named = all.filter { name != null && (it as? PsiNamedElement)?.name == name }
    return named.ifEmpty { all }.map(::source).distinct()
}

/** The declarations of the types `type` names, outermost first. */
private fun declarations(type: Ty): List<PsiElement> =
    when (type) {
        is TyAdt -> listOf(type.item) + type.typeArguments.flatMap(::declarations)
        is TyRef -> declarations(type.referenced)
        is TyTuple -> type.types.flatMap(::declarations)
        is TyArray -> declarations(type.base)
        is TySlice -> declarations(type.elementType)
        else -> emptyList()
    }

/** Where a declaration stands: its file and its name. */
fun identity(element: PsiElement): Pair<String?, Int> =
    element.containingFile?.virtualFile?.path to
        ((element as? PsiNameIdentifierOwner)?.nameIdentifier ?: element).textRange.startOffset
