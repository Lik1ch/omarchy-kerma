#include "proc.h"

#include "i18n.h"

#include <QProcess>

ProcResult runProc(const QString &program, const QStringList &args, int timeoutMs, const QByteArray &input) {
    ProcResult result;
    QProcess process;
    process.start(program, args);
    if (!process.waitForStarted(3000)) {
        result.err = T("Could not start %1").arg(program);
        return result;
    }
    if (!input.isEmpty())
        process.write(input);
    process.closeWriteChannel();
    if (!process.waitForFinished(timeoutMs)) {
        process.kill();
        process.waitForFinished(1000);
        result.err = T("%1 is not responding").arg(program);
        return result;
    }
    result.code = process.exitCode();
    result.out = QString::fromUtf8(process.readAllStandardOutput());
    result.err = QString::fromUtf8(process.readAllStandardError());
    result.ok = process.exitStatus() == QProcess::NormalExit && result.code == 0;
    return result;
}

bool startDetached(const QString &program, const QStringList &args) {
    return QProcess::startDetached(program, args);
}
