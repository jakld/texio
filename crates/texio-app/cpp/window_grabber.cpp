// SPDX-License-Identifier: GPL-3.0-or-later
#include "texio-app/cpp/window_grabber.h"

#include <QtGui/QImage>

namespace texio {

bool WindowGrabber::grab(QQuickWindow *window, const QString &path) const
{
    if (!window)
        return false;
    return window->grabWindow().save(path);
}

} // namespace texio
