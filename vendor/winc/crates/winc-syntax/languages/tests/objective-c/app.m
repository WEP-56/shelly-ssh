#import <Foundation/Foundation.h>
@interface App : NSObject
@property (nonatomic) NSString *name;
@end
@implementation App
- (void)run { NSLog(@"%@ %d", self.name, @1.0); }
@end
