# Быстрый прогон тестов для Windows под Wine. Не заменяет проверку в Windows.
# Задания CI работают от root, поэтому префикс Wine создаётся для root.
FROM archlinux:latest
RUN pacman -Syu --noconfirm --needed wine xorg-server-xvfb mesa python ttf-dejavu noto-fonts \
 && pacman -Scc --noconfirm
ENV WINEDEBUG=-all WINEPREFIX=/root/.wine LANG=C.UTF-8
RUN wineboot --init && wineserver -w
