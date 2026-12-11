/* xwin-grab WINDOW-ID > frame.ppm
 *
 * Writes an X11 window's own contents as a PPM image. It reads the window's composite
 * pixmap instead of the screen, so windows on top of it do not get into the picture
 * (under xwayland-satellite every X window sits at 0,0, so they nearly always overlap).
 */
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/Xcomposite.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
  if (argc != 2) {
    fprintf(stderr, "usage: xwin-grab WINDOW-ID > frame.ppm\n");
    return 2;
  }
  Display *d = XOpenDisplay(NULL);
  if (!d) return 1;
  Window w = (Window)strtoul(argv[1], NULL, 0);
  XWindowAttributes a;
  if (!XGetWindowAttributes(d, w, &a) || a.map_state != IsViewable) return 1;
  Pixmap p = XCompositeNameWindowPixmap(d, w);
  XImage *img = XGetImage(d, p, 0, 0, a.width, a.height, AllPlanes, ZPixmap);
  if (!img || img->bits_per_pixel < 24) return 1;

  printf("P6\n%d %d\n255\n", a.width, a.height);
  for (int y = 0; y < a.height; y++)
    for (int x = 0; x < a.width; x++) {
      unsigned long px = XGetPixel(img, x, y);
      putchar((px >> 16) & 0xff);
      putchar((px >> 8) & 0xff);
      putchar(px & 0xff);
    }
  XDestroyImage(img);
  XFreePixmap(d, p);
  XCloseDisplay(d);
  return 0;
}
