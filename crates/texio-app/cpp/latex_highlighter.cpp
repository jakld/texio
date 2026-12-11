// SPDX-License-Identifier: GPL-3.0-or-later
#include "texio-app/cpp/latex_highlighter.h"

#include "texio-app/src/highlight_bridge.cxx.h"
#include "texio-app/cpp/window_grabber.h"

#include <QtGui/QColor>
#include <QtGui/QFont>
#include <QtQml/QQmlEngine>

namespace texio {

namespace {
// Order matches texio_core::highlight::TokenKind.
constexpr std::array<const char*, 8> kKindNames = {
    "comment", "command", "keyword", "environment", "math", "brace", "verbatim", "heading",
};

QColor toColor(const QVariant& v)
{
    if (v.canConvert<QColor>())
        return v.value<QColor>();
    return QColor(v.toString());
}
} // namespace

LatexHighlighter::LatexHighlighter(QObject* parent)
    : QSyntaxHighlighter(parent)
{
    m_formats[7].setFontWeight(QFont::DemiBold);
}

QQuickTextDocument* LatexHighlighter::quickDocument() const
{
    return m_quickDocument;
}

void LatexHighlighter::setQuickDocument(QQuickTextDocument* document)
{
    if (m_quickDocument == document)
        return;
    m_quickDocument = document;
    setDocument(document ? document->textDocument() : nullptr);
    Q_EMIT quickDocumentChanged();
}

QVariantMap LatexHighlighter::colors() const
{
    return m_colors;
}

void LatexHighlighter::setColors(const QVariantMap& colors)
{
    m_colors = colors;
    for (std::size_t i = 0; i < kKindNames.size(); ++i) {
        const QVariant v = colors.value(QString::fromLatin1(kKindNames[i]));
        if (v.isValid())
            m_formats[i].setForeground(toColor(v));
        else
            m_formats[i].clearForeground();
    }
    Q_EMIT colorsChanged();
    rehighlight();
}

void LatexHighlighter::highlightBlock(const QString& text)
{
    const QByteArray utf8 = text.toUtf8();
    rust::Vec<HighlightSpan> spans;
    const int state = highlight_line(rust::Str(utf8.constData(), static_cast<std::size_t>(utf8.size())),
                                     previousBlockState(), spans);
    for (const HighlightSpan& span : spans) {
        if (span.kind < m_formats.size())
            setFormat(static_cast<int>(span.start), static_cast<int>(span.len), m_formats[span.kind]);
    }
    setCurrentBlockState(state);
}

void registerTexioTypes()
{
    qmlRegisterType<LatexHighlighter>("texio.native", 1, 0, "LatexHighlighter");
    qmlRegisterType<WindowGrabber>("texio.native", 1, 0, "WindowGrabber");
}

} // namespace texio
