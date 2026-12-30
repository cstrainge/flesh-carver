// What Finder, the file dialogs and Quick Look show of a .flesh file: the creature on butcher
// paper. Flesh Carver leaves a picture of each creature that it opens or saves in its cache, see
// crates/flesh-viewport/src/portrait.rs, and this only looks there. Without one it is the steak.
//
// mac-app.sh makes two extensions of this file, because Apple wants one for each kind.
#import <Cocoa/Cocoa.h>
#import <Quartz/Quartz.h>
#import <QuickLookThumbnailing/QuickLookThumbnailing.h>
#import <pwd.h>

// Has to be the same as in portrait.rs, and the folder also in preview.entitlements.
static NSString *const folder = @"Library/Caches/FleshCarver/Portraits/v1";

static NSURL *pictureOf(NSData *creature) {
    __block uint64_t number = 0xcbf29ce484222325;
    [creature enumerateByteRangesUsingBlock:^(const void *bytes, NSRange range, BOOL *stop) {
        for (NSUInteger i = 0; i < range.length; i++)
            number = (number ^ ((const uint8_t *)bytes)[i]) * 0x100000001b3;
    }];
    // In here, NSHomeDirectory() is a folder that belongs to the extension.
    NSString *home = @(getpwuid(getuid())->pw_dir);
    NSString *name = [NSString stringWithFormat:@"%016llx.png", number];
    return [NSURL fileURLWithPathComponents:@[ home, folder, name ]];
}

// The picture of the creature as its file is now, or nil. Flesh Carver takes it a moment after
// saving, but macOS asks at once and then keeps the answer, so this waits for a new file.
static NSImage *creatureIn(NSURL *file) {
    for (int tries = 0;; tries++) {
        NSData *text = [NSData dataWithContentsOfURL:file];
        if (!text) return nil;
        NSData *png = [NSData dataWithContentsOfURL:pictureOf(text)];
        NSImage *picture = png ? [[NSImage alloc] initWithData:png] : nil;
        if (picture) return picture;
        NSDate *changed = nil;
        [file removeAllCachedResourceValues];
        [file getResourceValue:&changed forKey:NSURLContentModificationDateKey error:nil];
        if (tries >= 16 || !changed || fabs(changed.timeIntervalSinceNow) > 10) return nil;
        [NSThread sleepForTimeInterval:0.25];
    }
}

static NSImage *art(NSString *name) {
    return [[NSBundle bundleForClass:NSClassFromString(@"FleshPreview")] imageForResource:name];
}

// As large as fits in there.
static NSRect fit(NSSize size, NSRect room) {
    CGFloat scale = MIN(room.size.width / size.width, room.size.height / size.height);
    NSSize fits = NSMakeSize(size.width * scale, size.height * scale);
    return NSMakeRect(NSMidX(room) - fits.width / 2, NSMidY(room) - fits.height / 2, fits.width, fits.height);
}

// With the numbers from crates/flesh-viewport/src/paper.rs.
static void drawOnPaper(NSImage *creature, NSRect page) {
    [art(@"paper") drawInRect:page];
    [NSGraphicsContext saveGraphicsState];
    // In pixels, whatever the scale of what this draws on.
    CGFloat pixels = CGContextGetUserSpaceToDeviceSpaceTransform(NSGraphicsContext.currentContext.CGContext).a;
    CGFloat width = page.size.width, high = page.size.height;
    NSShadow *shadow = [NSShadow new];
    shadow.shadowColor = [NSColor colorWithSRGBRed:26 / 255.0 green:8 / 255.0 blue:4 / 255.0 alpha:0.6];
    shadow.shadowOffset = NSMakeSize(0.016 * high * pixels, -0.023 * high * pixels);
    // Twice as much as what is called soft there.
    shadow.shadowBlurRadius = 0.028 * high * pixels;
    [shadow set];
    // A little below the middle, because of the bent corner.
    NSRect room = NSInsetRect(page, 0.095 * width, 0.15 * high);
    room.origin.y -= 0.035 * high;
    [creature drawInRect:fit(creature.size, room)];
    [NSGraphicsContext restoreGraphicsState];
}

@interface FleshPage : NSView
@property NSImage *creature;
@end

@implementation FleshPage
- (void)setFrameSize:(NSSize)size {
    [super setFrameSize:size];
    self.needsDisplay = YES;
}

- (void)drawRect:(NSRect)dirty {
    NSRect room = NSInsetRect(self.bounds, 12, 12);
    // In the narrow column of a file dialog there is no room for words.
    if (!self.creature && room.size.width > 260) {
        NSMutableParagraphStyle *middle = [NSMutableParagraphStyle new];
        middle.alignment = NSTextAlignmentCenter;
        NSRect line = room;
        line.size.height = 18;
        [@"Open it in Flesh Carver once to see it here." drawInRect:line withAttributes:@{
            NSFontAttributeName : [NSFont systemFontOfSize:12],
            NSForegroundColorAttributeName : NSColor.secondaryLabelColor,
            NSParagraphStyleAttributeName : middle,
        }];
        room.origin.y += 28;
        room.size.height -= 28;
    }
    NSImage *steak = art(@"steak");
    NSRect page = fit(steak.size, room);
    if (self.creature) {
        drawOnPaper(self.creature, page);
    } else {
        [steak drawInRect:page];
    }
}
@end

@interface FleshPreview : NSViewController <QLPreviewingController>
@end

@implementation FleshPreview
- (void)loadView {
    self.view = [[FleshPage alloc] initWithFrame:NSMakeRect(0, 0, 480, 600)];
    self.preferredContentSize = self.view.frame.size;
}

- (void)preparePreviewOfFileAtURL:(NSURL *)file completionHandler:(void (^)(NSError *))done {
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSImage *creature = creatureIn(file);
        dispatch_async(dispatch_get_main_queue(), ^{
            ((FleshPage *)self.view).creature = creature;
            self.view.needsDisplay = YES;
            done(nil);
        });
    });
}
@end

@interface FleshThumbnail : QLThumbnailProvider
@end

@implementation FleshThumbnail
- (void)provideThumbnailForFileRequest:(QLFileThumbnailRequest *)request
                     completionHandler:(void (^)(QLThumbnailReply *, NSError *))done {
    NSImage *creature = creatureIn(request.fileURL);
    if (!creature) {
        // Then macOS takes the icon of the file, which is the steak, and may ask again.
        done(nil, [NSError errorWithDomain:NSCocoaErrorDomain code:NSFileReadNoSuchFileError userInfo:nil]);
        return;
    }
    NSRect room = {NSZeroPoint, request.maximumSize};
    NSSize size = fit(art(@"paper").size, room).size;
    done([QLThumbnailReply replyWithContextSize:size currentContextDrawingBlock:^BOOL {
        drawOnPaper(creature, (NSRect){NSZeroPoint, size});
        return YES;
    }], nil);
}
@end
