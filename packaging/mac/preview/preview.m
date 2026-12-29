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

static void drawOnPaper(NSImage *creature, NSRect page) {
    [art(@"paper") drawInRect:page];
    [NSGraphicsContext saveGraphicsState];
    // In pixels, whatever the scale of what this draws on.
    CGFloat pixels = CGContextGetUserSpaceToDeviceSpaceTransform(NSGraphicsContext.currentContext.CGContext).a;
    CGFloat width = page.size.width;
    NSShadow *shadow = [NSShadow new];
    shadow.shadowColor = [NSColor colorWithRed:0.16 green:0.07 blue:0.03 alpha:0.6];
    shadow.shadowOffset = NSMakeSize(0.012 * width * pixels, -0.02 * width * pixels);
    shadow.shadowBlurRadius = 0.035 * width * pixels;
    [shadow set];
    // Below the bent corner.
    NSRect room = NSMakeRect(NSMinX(page) + 0.09 * width, NSMinY(page) + 0.09 * page.size.height,
                             0.82 * width, 0.72 * page.size.height);
    [creature drawInRect:fit(creature.size, room)];
    [NSGraphicsContext restoreGraphicsState];
}

@interface FleshPreview : NSViewController <QLPreviewingController>
@end

@implementation FleshPreview
- (void)loadView {
    self.view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 480, 600)];
}

- (void)preparePreviewOfFileAtURL:(NSURL *)file completionHandler:(void (^)(NSError *))done {
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSImage *creature = creatureIn(file);
        dispatch_async(dispatch_get_main_queue(), ^{
            [self show:creature];
            done(nil);
        });
    });
}

- (void)show:(NSImage *)creature {
    NSImage *steak = art(@"steak");
    NSImage *shown = !creature ? steak : [NSImage imageWithSize:steak.size flipped:NO drawingHandler:^(NSRect page) {
        drawOnPaper(creature, page);
        return YES;
    }];
    NSImageView *picture = [NSImageView imageViewWithImage:shown];
    picture.imageScaling = NSImageScaleProportionallyUpOrDown;
    // Or it would ask for as much room as the picture has pixels.
    for (int way = 0; way < 2; way++) {
        [picture setContentHuggingPriority:1 forOrientation:way];
        [picture setContentCompressionResistancePriority:1 forOrientation:way];
    }
    NSMutableArray *rows = [NSMutableArray arrayWithObject:picture];
    if (!creature) {
        NSTextField *hint = [NSTextField wrappingLabelWithString:@"Open it in Flesh Carver once to see it here."];
        hint.alignment = NSTextAlignmentCenter;
        hint.textColor = NSColor.secondaryLabelColor;
        [hint setContentCompressionResistancePriority:1 forOrientation:NSLayoutConstraintOrientationHorizontal];
        [rows addObject:hint];
    }
    NSStackView *all = [NSStackView stackViewWithViews:rows];
    all.orientation = NSUserInterfaceLayoutOrientationVertical;
    all.edgeInsets = NSEdgeInsetsMake(12, 12, 12, 12);
    all.frame = self.view.bounds;
    all.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [self.view addSubview:all];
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
